// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Asynchronous multi-slot requests on the legacy virtio-blk virtqueue.
//!
//! Each slot owns one DMA page and a fixed three-descriptor chain, so it can
//! be reused only after the used ring reports its head. The queue contract
//! keeps caller buffers alive until the completion is polled; writes are
//! copied into the slot at submission and reads are copied back on success.

use super::super::queue::{Buffer, DESC_F_WRITE};
use super::{
    VirtioBlk, DATA_OFFSET, HEADER_LEN, REQUEST_BYTES, REQ_FLUSH, REQ_IN, REQ_OUT, SECTOR_SIZE,
    STATUS_OFFSET,
};
use crate::block_io::{
    BlockCompletion, BlockDeviceOps, BlockOp, BlockRequest, BlockRequestId, BlockStatus,
    BlockSubmit,
};
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;
use alloc::vec::Vec;

/// One asynchronous request slot.
pub(super) struct AsyncSlot {
    buffer: DmaBuffer,
    head: u16,
    pending: Option<PendingRequest>,
}

struct PendingRequest {
    id: BlockRequestId,
    context: usize,
    lba: u64,
    data_addr: usize,
    data_len: u32,
    read: bool,
}

/// Allocate the per-slot DMA buffers before the device is marked ready.
pub(super) fn create_slots(count: usize, limit: u64) -> Result<Vec<AsyncSlot>, DriverError> {
    let mut slots = Vec::with_capacity(count);
    for index in 0..count {
        let buffer =
            DmaBuffer::new(REQUEST_BYTES, limit).map_err(|_| DriverError::DmaFailure)?;
        slots.push(AsyncSlot {
            buffer,
            head: (index as u16) * 3,
            pending: None,
        });
    }
    Ok(slots)
}

impl VirtioBlk {
    /// Submit one request without waiting for its completion.
    pub(super) fn submit_async(&mut self, request: &BlockRequest) -> BlockSubmit {
        let is_flush = request.operation == BlockOp::Flush;
        let kind = match request.operation {
            BlockOp::Read => REQ_IN,
            BlockOp::Write => REQ_OUT,
            BlockOp::Flush => {
                if !self.supports_flush {
                    return BlockSubmit::Rejected(BlockStatus::Invalid);
                }
                REQ_FLUSH
            }
        };
        if is_flush {
            if request.sectors != 0 || request.data_len != 0 {
                return BlockSubmit::Rejected(BlockStatus::Invalid);
            }
        } else if request.sectors != 1
            || request.data_len as usize != SECTOR_SIZE
            || request.data.is_null()
            || request.lba >= self.capacity
        {
            return BlockSubmit::Rejected(BlockStatus::Invalid);
        }
        if request.operation == BlockOp::Write && self.read_only {
            return BlockSubmit::Rejected(BlockStatus::Invalid);
        }
        let Some(index) = self.slots.iter().position(|slot| slot.pending.is_none()) else {
            return BlockSubmit::Rejected(BlockStatus::Busy);
        };
        let slot = &mut self.slots[index];
        let head = slot.head;
        let phys = slot.buffer.phys_addr();
        {
            let buffer = slot.buffer.as_mut_slice();
            buffer[0..4].copy_from_slice(&kind.to_le_bytes());
            buffer[4..8].copy_from_slice(&0u32.to_le_bytes());
            buffer[8..HEADER_LEN].copy_from_slice(&request.lba.to_le_bytes());
            buffer[STATUS_OFFSET] = 0xFF;
            if request.operation == BlockOp::Write {
                // SAFETY: the queue validated `data_len == 512`; the caller
                // keeps the buffer alive until the completion is polled, and
                // the slot data region holds one sector.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        request.data,
                        buffer[DATA_OFFSET..].as_mut_ptr(),
                        SECTOR_SIZE,
                    );
                }
            }
        }
        if request.operation == BlockOp::Write {
            self.ra.invalidate(request.lba);
        }
        slot.pending = Some(PendingRequest {
            id: request.id,
            context: request.context,
            lba: request.lba,
            data_addr: request.data as usize,
            data_len: request.data_len,
            read: request.operation == BlockOp::Read,
        });
        let flush_buffers = [
            Buffer {
                addr: phys,
                len: HEADER_LEN as u32,
                flags: 0,
            },
            Buffer {
                addr: phys + STATUS_OFFSET as u64,
                len: 1,
                flags: DESC_F_WRITE,
            },
        ];
        let data_flags = if kind == REQ_IN { DESC_F_WRITE } else { 0 };
        let rw_buffers = [
            Buffer {
                addr: phys,
                len: HEADER_LEN as u32,
                flags: 0,
            },
            Buffer {
                addr: phys + DATA_OFFSET as u64,
                len: SECTOR_SIZE as u32,
                flags: data_flags,
            },
            Buffer {
                addr: phys + STATUS_OFFSET as u64,
                len: 1,
                flags: DESC_F_WRITE,
            },
        ];
        let result = if is_flush {
            self.queue.prepare_chain(head, &flush_buffers)
        } else {
            self.queue.prepare_chain(head, &rw_buffers)
        };
        if result.is_err() {
            self.slots[index].pending = None;
            return BlockSubmit::Rejected(BlockStatus::Invalid);
        }
        self.queue.publish(head);
        self.pci.notify(0);
        BlockSubmit::Pending
    }

    /// Poll one completion from the used ring.
    pub(super) fn poll_async(&mut self) -> Option<BlockCompletion> {
        let used_id = self.queue.poll_used()?;
        self.pci.ack_interrupt();
        let head = used_id as usize;
        if head % 3 != 0 {
            return None;
        }
        let slot = self.slots.get_mut(head / 3)?;
        let pending = slot.pending.take()?;
        let status = match slot.buffer.as_slice()[STATUS_OFFSET] {
            0 => BlockStatus::Success,
            1 => BlockStatus::IoError,
            2 => BlockStatus::Invalid,
            _ => BlockStatus::IoError,
        };
        if status == BlockStatus::Success && pending.read {
            let source = &slot.buffer.as_slice()[DATA_OFFSET..DATA_OFFSET + SECTOR_SIZE];
            // SAFETY: `submit_async` validated `data_len == 512` and the queue
            // contract guarantees the caller buffer is valid until this
            // terminal completion is returned.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    source.as_ptr(),
                    pending.data_addr as *mut u8,
                    pending.data_len as usize,
                );
            }
            if super::read_ahead::ReadAhead::enabled() {
                let mut data = [0u8; SECTOR_SIZE];
                data.copy_from_slice(source);
                self.ra.insert(pending.lba, &data, false);
            }
        }
        Some(BlockCompletion {
            id: pending.id,
            status,
            context: pending.context,
        })
    }

    /// Reset the device and release all slot state.
    pub(super) fn reset_async(&mut self) -> bool {
        if self.recover().is_err() {
            return false;
        }
        for slot in &mut self.slots {
            slot.pending = None;
        }
        self.ra = super::read_ahead::ReadAhead::new();
        true
    }

    /// Whether any asynchronous request is still owned by the device.
    pub(super) fn has_pending_async(&self) -> bool {
        self.slots.iter().any(|slot| slot.pending.is_some())
    }

    /// Number of allocated asynchronous request slots.
    pub(super) fn async_slot_count(&self) -> usize {
        self.slots.len()
    }
}

/// Block-device adapter over the virtio-blk controller.
pub struct VirtioBlockDevice;

/// Static adapter passed to [`BlockQueue`](crate::block_io::BlockQueue).
pub static VIRTIO_BLOCK_DEVICE: VirtioBlockDevice = VirtioBlockDevice;

impl BlockDeviceOps for VirtioBlockDevice {
    fn submit(&self, request: &BlockRequest) -> BlockSubmit {
        match super::INSTANCE.lock().as_mut() {
            Some(controller) => controller.submit_async(request),
            None => BlockSubmit::Rejected(BlockStatus::NotReady),
        }
    }

    fn poll_completion(&self) -> Option<BlockCompletion> {
        super::INSTANCE
            .lock()
            .as_mut()
            .and_then(|controller| controller.poll_async())
    }

    fn cancel(&self, _id: BlockRequestId) -> bool {
        // The legacy transport has no per-request cancel; the queue falls back
        // to reset, which quiesces the device and releases every slot buffer.
        false
    }

    fn reset(&self) -> bool {
        match super::INSTANCE.lock().as_mut() {
            Some(controller) => controller.reset_async(),
            None => false,
        }
    }

    fn capacity(&self) -> u64 {
        super::INSTANCE
            .lock()
            .as_ref()
            .map_or(0, |controller| controller.capacity)
    }

    fn max_transfer_sectors(&self) -> u16 {
        1
    }

    fn supports_flush(&self) -> bool {
        super::INSTANCE
            .lock()
            .as_ref()
            .is_some_and(|controller| controller.supports_flush)
    }
}
