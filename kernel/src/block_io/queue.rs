// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Bounded block request queue.
//!
//! The queue is single-owner (`&mut self`): callers must serialize access or
//! hold an external lock. Device completion is polled explicitly rather than
//! delivered from an interrupt callback, which keeps the kernel contract
//! deterministic and free of lock re-entry during early boot.

use super::{
    BlockDeviceOps, BlockOp, BlockRequest, BlockRequestId, BlockStatus, BlockSubmit,
    MAX_QUEUE_DEPTH, MAX_SECTORS_PER_REQUEST, SECTOR_SIZE,
};
use core::sync::atomic::Ordering;

/// Terminal result drained from a [`BlockQueue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockCompletion {
    /// Request identifier supplied at submission.
    pub id: BlockRequestId,
    /// Terminal status.
    pub status: BlockStatus,
    /// Opaque caller context supplied at submission.
    pub context: usize,
}

/// Error returned while submitting or cancelling a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockSubmitError {
    /// All queue slots are occupied, including undrained completions.
    QueueFull,
    /// Queue depth must be in `1..=MAX_QUEUE_DEPTH`.
    InvalidDepth,
    /// Request fields violate the block contract.
    InvalidRequest,
    /// A live or undrained request already uses this identifier.
    DuplicateId,
    /// Operation is not supported by the device.
    UnsupportedOperation,
    /// Device refused the request with the given status.
    DeviceRejected(BlockStatus),
    /// No queued or completed request has this identifier.
    RequestNotFound,
    /// Request exists but is not pending (already completed/undrained).
    NotPending,
    /// Device refused to cancel the pending request.
    CancelRefused,
    /// Device refused to reset and discard in-flight requests.
    ResetFailed,
}

/// Queue occupancy and lifetime counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockQueueStats {
    /// Configured maximum number of occupied slots.
    pub depth: usize,
    /// Occupied slots (pending plus undrained completions).
    pub len: u64,
    /// Pending requests still owned by the device.
    pub pending: u64,
    /// Terminal completions produced, including errors and timeouts.
    pub completed: u64,
    /// Requests whose first deadline expired (counted once).
    pub timeouts: u64,
    /// Requests completed with `Cancelled`.
    pub cancelled: u64,
    /// Requests completed with `IoError`, `Invalid`, `NotReady` or `Busy`.
    pub failed: u64,
    /// Submissions refused locally or by the device.
    pub rejected: u64,
    /// Device completions for unknown or non-pending identifiers.
    pub unexpected_completions: u64,
}

#[derive(Clone, Copy)]
enum Entry {
    Free,
    Pending {
        request: BlockRequest,
        deadline_tick: u64,
        timeout_recorded: bool,
    },
    Done {
        completion: BlockCompletion,
        done_seq: u64,
    },
}

/// Bounded queue with asynchronous completion polling and a safe synchronous
/// fallback.
pub struct BlockQueue {
    depth: usize,
    slots: [Entry; MAX_QUEUE_DEPTH],
    next_done_seq: u64,
    completed: u64,
    timeouts: u64,
    cancelled: u64,
    failed: u64,
    rejected: u64,
    unexpected_completions: u64,
}

impl BlockQueue {
    /// Create a queue with `depth` slots (`1..=MAX_QUEUE_DEPTH`).
    pub fn new(depth: usize) -> Result<Self, BlockSubmitError> {
        if depth == 0 || depth > MAX_QUEUE_DEPTH {
            return Err(BlockSubmitError::InvalidDepth);
        }
        Ok(Self {
            depth,
            slots: [Entry::Free; MAX_QUEUE_DEPTH],
            next_done_seq: 0,
            completed: 0,
            timeouts: 0,
            cancelled: 0,
            failed: 0,
            rejected: 0,
            unexpected_completions: 0,
        })
    }

    /// Number of occupied slots.
    pub fn len(&self) -> usize {
        let mut count = 0usize;
        for slot in &self.slots {
            if !matches!(slot, Entry::Free) {
                count += 1;
            }
        }
        count
    }

    /// Whether at least one slot is free.
    pub fn has_room(&self) -> bool {
        self.find_free().is_some()
    }

    /// Current occupancy and counters.
    pub fn stats(&self) -> BlockQueueStats {
        let mut len = 0u64;
        let mut pending = 0u64;
        for slot in &self.slots {
            match slot {
                Entry::Free => {}
                Entry::Pending { .. } => {
                    len += 1;
                    pending += 1;
                }
                Entry::Done { .. } => len += 1,
            }
        }
        BlockQueueStats {
            depth: self.depth,
            len,
            pending,
            completed: self.completed,
            timeouts: self.timeouts,
            cancelled: self.cancelled,
            failed: self.failed,
            rejected: self.rejected,
            unexpected_completions: self.unexpected_completions,
        }
    }

    /// Submit using the current 100 Hz PIT tick.
    pub fn submit(
        &mut self,
        device: &dyn BlockDeviceOps,
        request: BlockRequest,
    ) -> Result<(), BlockSubmitError> {
        let now = current_tick();
        self.submit_at(device, request, now)
    }

    /// Submit with an explicit 100 Hz tick value.
    ///
    /// A synchronous device returns [`BlockSubmit::Completed`] and the result
    /// is queued for [`Self::poll_completion_at`]; an asynchronous device
    /// returns [`BlockSubmit::Pending`] and later reports through
    /// [`BlockDeviceOps::poll_completion`].
    pub fn submit_at(
        &mut self,
        device: &dyn BlockDeviceOps,
        request: BlockRequest,
        now_tick: u64,
    ) -> Result<(), BlockSubmitError> {
        validate_request(device, &request)?;
        if self.id_in_use(request.id) {
            return Err(BlockSubmitError::DuplicateId);
        }
        let Some(slot) = self.find_free() else {
            self.rejected = self.rejected.saturating_add(1);
            return Err(BlockSubmitError::QueueFull);
        };
        match device.submit(&request) {
            BlockSubmit::Pending => {
                self.slots[slot] = Entry::Pending {
                    request,
                    deadline_tick: now_tick.saturating_add(request.timeout_ticks),
                    timeout_recorded: false,
                };
                Ok(())
            }
            BlockSubmit::Completed(status) => {
                let completion = BlockCompletion {
                    id: request.id,
                    status,
                    context: request.context,
                };
                self.set_done(slot, completion);
                Ok(())
            }
            BlockSubmit::Rejected(status) => {
                self.rejected = self.rejected.saturating_add(1);
                Err(BlockSubmitError::DeviceRejected(status))
            }
        }
    }

    /// Poll device completions and timeouts using the current 100 Hz PIT tick.
    pub fn poll_completion(&mut self, device: &dyn BlockDeviceOps) -> Option<BlockCompletion> {
        let now = current_tick();
        self.poll_completion_at(device, now)
    }

    /// Poll device completions, enforce deadlines at `now_tick`, and return
    /// the oldest terminal completion in device-report order.
    pub fn poll_completion_at(
        &mut self,
        device: &dyn BlockDeviceOps,
        now_tick: u64,
    ) -> Option<BlockCompletion> {
        self.drain_device(device);
        self.process_timeouts(device, now_tick);
        self.take_oldest()
    }

    /// Cancel a pending request. On success the terminal `Cancelled`
    /// completion remains queued until polled.
    pub fn cancel(
        &mut self,
        device: &dyn BlockDeviceOps,
        id: BlockRequestId,
    ) -> Result<(), BlockSubmitError> {
        if id.0 == 0 {
            return Err(BlockSubmitError::RequestNotFound);
        }
        if self.find_done(id).is_some() {
            return Err(BlockSubmitError::NotPending);
        }
        let Some(slot) = self.find_pending(id) else {
            return Err(BlockSubmitError::RequestNotFound);
        };
        if device.cancel(id) {
            self.finish_pending(slot, BlockStatus::Cancelled);
            Ok(())
        } else {
            Err(BlockSubmitError::CancelRefused)
        }
    }

    /// Quiesce the device and complete every pending request with `NotReady`.
    /// Returns the number of aborted requests.
    pub fn reset(&mut self, device: &dyn BlockDeviceOps) -> Result<usize, BlockSubmitError> {
        if !device.reset() {
            return Err(BlockSubmitError::ResetFailed);
        }
        let mut aborted = 0usize;
        for slot in 0..self.depth {
            if matches!(self.slots[slot], Entry::Pending { .. }) {
                self.finish_pending(slot, BlockStatus::NotReady);
                aborted += 1;
            }
        }
        Ok(aborted)
    }

    fn find_free(&self) -> Option<usize> {
        for index in 0..self.depth {
            if matches!(self.slots[index], Entry::Free) {
                return Some(index);
            }
        }
        None
    }

    fn find_pending(&self, id: BlockRequestId) -> Option<usize> {
        for index in 0..self.depth {
            if let Entry::Pending { request, .. } = self.slots[index] {
                if request.id == id {
                    return Some(index);
                }
            }
        }
        None
    }

    fn find_done(&self, id: BlockRequestId) -> Option<usize> {
        for index in 0..self.depth {
            if let Entry::Done { completion, .. } = self.slots[index] {
                if completion.id == id {
                    return Some(index);
                }
            }
        }
        None
    }

    fn id_in_use(&self, id: BlockRequestId) -> bool {
        self.find_pending(id).is_some() || self.find_done(id).is_some()
    }

    fn set_done(&mut self, slot: usize, completion: BlockCompletion) {
        self.slots[slot] = Entry::Done {
            completion,
            done_seq: self.next_done_seq,
        };
        self.next_done_seq = self.next_done_seq.wrapping_add(1);
        self.completed = self.completed.saturating_add(1);
        match completion.status {
            BlockStatus::Cancelled => {
                self.cancelled = self.cancelled.saturating_add(1);
            }
            BlockStatus::IoError
            | BlockStatus::Invalid
            | BlockStatus::NotReady
            | BlockStatus::Busy => {
                self.failed = self.failed.saturating_add(1);
            }
            BlockStatus::Success | BlockStatus::Timeout => {}
        }
    }

    fn finish_pending(&mut self, slot: usize, status: BlockStatus) {
        if let Entry::Pending { request, .. } = self.slots[slot] {
            let completion = BlockCompletion {
                id: request.id,
                status,
                context: request.context,
            };
            self.set_done(slot, completion);
        }
    }

    fn drain_device(&mut self, device: &dyn BlockDeviceOps) {
        for _ in 0..self.depth {
            let Some(completion) = device.poll_completion() else {
                break;
            };
            if let Some(slot) = self.find_pending(completion.id) {
                self.finish_pending(slot, completion.status);
            } else {
                self.unexpected_completions = self.unexpected_completions.saturating_add(1);
            }
        }
    }

    fn process_timeouts(&mut self, device: &dyn BlockDeviceOps, now_tick: u64) {
        for index in 0..self.depth {
            let (id, deadline_tick, recorded) = match self.slots[index] {
                Entry::Pending {
                    request,
                    deadline_tick,
                    timeout_recorded,
                } => (request.id, deadline_tick, timeout_recorded),
                _ => continue,
            };
            if now_tick < deadline_tick {
                continue;
            }
            if !recorded {
                if let Entry::Pending {
                    timeout_recorded,
                    ..
                } = &mut self.slots[index]
                {
                    *timeout_recorded = true;
                }
                self.timeouts = self.timeouts.saturating_add(1);
            }
            if device.cancel(id) {
                self.finish_pending(index, BlockStatus::Timeout);
                continue;
            }
            if device.reset() {
                self.finish_pending(index, BlockStatus::Timeout);
                for other in 0..self.depth {
                    if other == index {
                        continue;
                    }
                    if matches!(self.slots[other], Entry::Pending { .. }) {
                        self.finish_pending(other, BlockStatus::NotReady);
                    }
                }
                break;
            }
        }
    }

    fn take_oldest(&mut self) -> Option<BlockCompletion> {
        let mut best: Option<(usize, u64)> = None;
        for index in 0..self.depth {
            if let Entry::Done { done_seq, .. } = self.slots[index] {
                let replace = match best {
                    None => true,
                    Some((_, seq)) => done_seq < seq,
                };
                if replace {
                    best = Some((index, done_seq));
                }
            }
        }
        let (slot, _) = best?;
        if let Entry::Done { completion, .. } = self.slots[slot] {
            self.slots[slot] = Entry::Free;
            Some(completion)
        } else {
            None
        }
    }
}

/// Current 100 Hz PIT tick value used for deadlines.
pub fn current_tick() -> u64 {
    crate::arch::interrupts::TICKS.load(Ordering::Acquire)
}

fn validate_request(
    device: &dyn BlockDeviceOps,
    request: &BlockRequest,
) -> Result<(), BlockSubmitError> {
    if request.id.0 == 0 || request.timeout_ticks == 0 {
        return Err(BlockSubmitError::InvalidRequest);
    }
    match request.operation {
        BlockOp::Flush => {
            if request.sectors != 0 || request.data_len != 0 {
                return Err(BlockSubmitError::InvalidRequest);
            }
            if !device.supports_flush() {
                return Err(BlockSubmitError::UnsupportedOperation);
            }
        }
        BlockOp::Read | BlockOp::Write => {
            if request.sectors == 0 || request.data.is_null() {
                return Err(BlockSubmitError::InvalidRequest);
            }
            let max_sectors = device.max_transfer_sectors().min(MAX_SECTORS_PER_REQUEST);
            if request.sectors > max_sectors {
                return Err(BlockSubmitError::InvalidRequest);
            }
            let expected_len = (request.sectors as u32).saturating_mul(SECTOR_SIZE as u32);
            if request.data_len != expected_len {
                return Err(BlockSubmitError::InvalidRequest);
            }
            let end_lba = request
                .lba
                .checked_add(request.sectors as u64)
                .ok_or(BlockSubmitError::InvalidRequest)?;
            if end_lba > device.capacity() {
                return Err(BlockSubmitError::InvalidRequest);
            }
        }
    }
    Ok(())
}
