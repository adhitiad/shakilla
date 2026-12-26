// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Timeout, cancel and reset cases for the block I/O self-test.

use super::mock::MockDevice;
use super::{allocate_request_id, new_queue, require, BlockOp, BlockRequest, BlockStatus, BlockSubmitError, SECTOR_SIZE};

pub(super) fn run() -> Result<(), &'static str> {
    let mut buffer = [0u8; SECTOR_SIZE];
    let ptr = buffer.as_mut_ptr();
    let len = SECTOR_SIZE as u32;

    let cancel_device = MockDevice::new(64, 8, false);
    cancel_device.set_cancel_ok(true);
    let mut queue = new_queue(2)?;
    let first = allocate_request_id();
    let request =
        BlockRequest::new(first, 1, 1, BlockOp::Read, ptr, len).with_timeout_ticks(2);
    queue
        .submit_at(&cancel_device, request, 100)
        .map_err(|_| "timeout submit failed")?;
    require(
        queue.poll_completion_at(&cancel_device, 101).is_none(),
        "not expired yet",
    )?;
    let completion = queue
        .poll_completion_at(&cancel_device, 102)
        .ok_or("timeout completion missing")?;
    require(completion.status == BlockStatus::Timeout, "timeout status")?;
    require(
        cancel_device.cancels() == 1,
        "cancel requested on timeout",
    )?;
    require(cancel_device.resets() == 0, "reset not needed")?;
    require(queue.stats().timeouts == 1, "timeout counted")?;

    let reset_device = MockDevice::new(64, 8, false);
    reset_device.set_cancel_ok(false);
    reset_device.set_reset_ok(true);
    let mut queue = new_queue(2)?;
    let timed = allocate_request_id();
    let other = allocate_request_id();
    let timed_request =
        BlockRequest::new(timed, 2, 1, BlockOp::Read, ptr, len).with_timeout_ticks(2);
    let other_request = BlockRequest::new(other, 3, 1, BlockOp::Write, ptr, len);
    queue
        .submit_at(&reset_device, timed_request, 10)
        .map_err(|_| "reset timeout submit failed")?;
    queue
        .submit_at(&reset_device, other_request, 10)
        .map_err(|_| "reset other submit failed")?;
    let completion = queue
        .poll_completion_at(&reset_device, 12)
        .ok_or("reset timeout missing")?;
    require(
        completion.id == timed && completion.status == BlockStatus::Timeout,
        "timed-out first",
    )?;
    let completion = queue
        .poll_completion_at(&reset_device, 12)
        .ok_or("reset abort missing")?;
    require(
        completion.id == other && completion.status == BlockStatus::NotReady,
        "other aborted",
    )?;
    require(reset_device.resets() == 1, "device reset after cancel refusal")?;
    require(
        queue.stats().timeouts == 1 && queue.stats().failed == 1,
        "reset stats",
    )?;
    require(queue.len() == 0, "reset queue drained")?;

    let stuck_device = MockDevice::new(64, 8, false);
    let mut queue = new_queue(1)?;
    let stuck = allocate_request_id();
    let request =
        BlockRequest::new(stuck, 4, 1, BlockOp::Read, ptr, len).with_timeout_ticks(1);
    queue
        .submit_at(&stuck_device, request, 50)
        .map_err(|_| "stuck submit failed")?;
    require(
        queue.poll_completion_at(&stuck_device, 51).is_none(),
        "stuck stays pending",
    )?;
    require(
        queue.stats().timeouts == 1 && queue.stats().pending == 1,
        "timeout once",
    )?;
    require(
        queue.poll_completion_at(&stuck_device, 60).is_none(),
        "still pending",
    )?;
    require(queue.stats().timeouts == 1, "timeout not double counted")?;
    require(
        stuck_device.cancels() == 2 && stuck_device.resets() == 2,
        "cancel/reset retried",
    )?;
    stuck_device.complete(stuck, BlockStatus::Success, 0);
    let completion = queue
        .poll_completion_at(&stuck_device, 61)
        .ok_or("late completion missing")?;
    require(completion.status == BlockStatus::Success, "late success accepted")?;

    let cancel_device = MockDevice::new(64, 8, false);
    cancel_device.set_cancel_ok(true);
    let mut queue = new_queue(1)?;
    let cancelled = allocate_request_id();
    let request = BlockRequest::new(cancelled, 5, 1, BlockOp::Read, ptr, len);
    queue
        .submit_at(&cancel_device, request, 0)
        .map_err(|_| "cancel submit failed")?;
    queue
        .cancel(&cancel_device, cancelled)
        .map_err(|_| "explicit cancel failed")?;
    let completion = queue
        .poll_completion_at(&cancel_device, 0)
        .ok_or("cancelled completion missing")?;
    require(completion.status == BlockStatus::Cancelled, "cancelled status")?;
    require(queue.stats().cancelled == 1, "cancelled counted")?;
    require(
        queue.cancel(&cancel_device, cancelled) == Err(BlockSubmitError::RequestNotFound),
        "unknown cancel rejected",
    )?;

    let refused_device = MockDevice::new(64, 8, false);
    let mut queue = new_queue(1)?;
    let refused = allocate_request_id();
    let request = BlockRequest::new(refused, 6, 1, BlockOp::Read, ptr, len);
    queue
        .submit_at(&refused_device, request, 0)
        .map_err(|_| "refused submit failed")?;
    require(
        queue.cancel(&refused_device, refused) == Err(BlockSubmitError::CancelRefused),
        "refused cancel reported",
    )?;
    require(queue.stats().pending == 1, "refused cancel keeps pending")?;
    refused_device.complete(refused, BlockStatus::Success, 0);
    require(
        queue.poll_completion_at(&refused_device, 0).is_some(),
        "pending completed after refusal",
    )?;

    let reset_device = MockDevice::new(64, 8, false);
    reset_device.set_reset_ok(true);
    let mut queue = new_queue(2)?;
    for lba in 0..2 {
        let id = allocate_request_id();
        let request = BlockRequest::new(id, lba, 1, BlockOp::Read, ptr, len);
        queue
            .submit_at(&reset_device, request, 0)
            .map_err(|_| "explicit reset submit failed")?;
    }
    require(queue.reset(&reset_device) == Ok(2), "explicit reset count")?;
    let first = queue
        .poll_completion_at(&reset_device, 0)
        .ok_or("reset first missing")?;
    let second = queue
        .poll_completion_at(&reset_device, 0)
        .ok_or("reset second missing")?;
    require(
        first.status == BlockStatus::NotReady && second.status == BlockStatus::NotReady,
        "reset not-ready",
    )?;
    require(queue.stats().failed == 2, "reset failures counted")?;

    let failed_reset = MockDevice::new(64, 8, false);
    let mut queue = new_queue(1)?;
    let id = allocate_request_id();
    let request = BlockRequest::new(id, 0, 1, BlockOp::Read, ptr, len);
    queue
        .submit_at(&failed_reset, request, 0)
        .map_err(|_| "failed reset submit failed")?;
    require(
        queue.reset(&failed_reset) == Err(BlockSubmitError::ResetFailed),
        "failed reset reported",
    )?;
    require(queue.stats().pending == 1, "failed reset keeps pending")?;

    // Device-removal contract (no hotplug in QEMU): removed device rejects new
    // submits as NotReady; in-flight requests remain pending unless the device
    // can prove buffers are no longer in use (reset/cancel success).
    let removed = MockDevice::new(64, 8, false);
    removed.set_mode(super::mock::MockMode::Reject(BlockStatus::NotReady));
    let mut queue = new_queue(1)?;
    let id = allocate_request_id();
    let request = BlockRequest::new(id, 0, 1, BlockOp::Read, ptr, len);
    let err = queue.submit_at(&removed, request, 0);
    require(
        matches!(err, Err(BlockSubmitError::DeviceRejected(BlockStatus::NotReady))),
        "removed device rejects submit",
    )?;
    require(queue.len() == 0, "rejected submit not queued")?;
    Ok(())
}