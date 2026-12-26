// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Deterministic block I/O queue self-test.
//!
//! Exercises the bounded queue, synchronous fallback, asynchronous
//! completion ordering, validation, timeout/cancel/reset and error paths with
//! the scripted mock device. No timing or hardware is required; tick values
//! are injected explicitly.

mod mock;
mod timeout;

use super::{
    allocate_request_id, BlockOp, BlockQueue, BlockQueueStats, BlockRequest, BlockRequestId,
    BlockStatus, BlockSubmitError, MAX_QUEUE_DEPTH, MAX_SECTORS_PER_REQUEST, SECTOR_SIZE,
};
use mock::{MockDevice, MockMode};

pub(super) fn require(condition: bool, message: &'static str) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err(message)
    }
}

pub(super) fn new_queue(depth: usize) -> Result<BlockQueue, &'static str> {
    match BlockQueue::new(depth) {
        Ok(queue) => Ok(queue),
        Err(_) => Err("queue construction failed"),
    }
}

fn expect_error(
    queue: &mut BlockQueue,
    device: &MockDevice,
    request: BlockRequest,
    now: u64,
) -> Result<BlockSubmitError, &'static str> {
    match queue.submit_at(device, request, now) {
        Ok(()) => Err("invalid request was accepted"),
        Err(error) => Ok(error),
    }
}

fn queue_limits() -> Result<(), &'static str> {
    require(SECTOR_SIZE == 512, "sector size contract")?;
    require(MAX_SECTORS_PER_REQUEST == 128, "max transfer contract")?;
    require(MAX_QUEUE_DEPTH == 16, "max queue depth contract")?;
    require(
        matches!(BlockQueue::new(0), Err(BlockSubmitError::InvalidDepth)),
        "zero depth rejected",
    )?;
    require(
        matches!(
            BlockQueue::new(MAX_QUEUE_DEPTH + 1),
            Err(BlockSubmitError::InvalidDepth)
        ),
        "oversized depth rejected",
    )?;
    let queue = new_queue(MAX_QUEUE_DEPTH)?;
    let stats: BlockQueueStats = queue.stats();
    require(stats.depth == MAX_QUEUE_DEPTH, "depth reported")?;
    require(stats.len == 0 && stats.pending == 0, "new queue empty")?;
    require(queue.has_room(), "new queue has room")?;
    Ok(())
}

fn sync_fallback_and_depth() -> Result<(), &'static str> {
    let device = MockDevice::new(64, 8, true);
    let mut queue = new_queue(1)?;
    let mut buffer = [0u8; SECTOR_SIZE];

    device.set_mode(MockMode::Immediate(BlockStatus::Success));
    let first = allocate_request_id();
    require(first.value() != 0, "request id is nonzero")?;
    let request = BlockRequest::new(
        first,
        5,
        1,
        BlockOp::Write,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    queue
        .submit(&device, request)
        .map_err(|_| "sync submit failed")?;
    let stats = queue.stats();
    require(
        stats.len == 1 && stats.pending == 0,
        "sync completion occupies slot",
    )?;
    require(stats.completed == 1, "sync completion counted")?;
    require(!queue.has_room(), "undrained completion fills depth")?;

    let blocked = BlockRequest::new(
        allocate_request_id(),
        6,
        1,
        BlockOp::Write,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    require(
        matches!(queue.submit(&device, blocked), Err(BlockSubmitError::QueueFull)),
        "queue full while completion is undrained",
    )?;

    let completion = queue
        .poll_completion(&device)
        .ok_or("missing synchronous completion")?;
    require(completion.id == first, "completion id preserved")?;
    require(
        completion.status == BlockStatus::Success,
        "completion success",
    )?;
    require(stack_drained(&queue), "drained slot released")?;

    device.set_mode(MockMode::Immediate(BlockStatus::IoError));
    let second = allocate_request_id();
    let request = BlockRequest::new(
        second,
        7,
        1,
        BlockOp::Read,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    queue
        .submit(&device, request)
        .map_err(|_| "error submit failed")?;
    let completion = queue
        .poll_completion(&device)
        .ok_or("missing error completion")?;
    require(completion.status == BlockStatus::IoError, "error propagated")?;
    require(queue.stats().failed == 1, "failed counter updated")?;

    device.set_mode(MockMode::Immediate(BlockStatus::Invalid));
    let invalid = allocate_request_id();
    let request = BlockRequest::new(
        invalid,
        8,
        1,
        BlockOp::Read,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    queue
        .submit(&device, request)
        .map_err(|_| "invalid submit failed")?;
    let completion = queue
        .poll_completion(&device)
        .ok_or("missing invalid completion")?;
    require(
        completion.status == BlockStatus::Invalid,
        "invalid status propagated",
    )?;
    require(queue.stats().failed == 2, "invalid counted as failure")?;

    device.set_mode(MockMode::Reject(BlockStatus::Busy));
    let rejected = BlockRequest::new(
        allocate_request_id(),
        9,
        1,
        BlockOp::Read,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    require(
        matches!(
            queue.submit(&device, rejected),
            Err(BlockSubmitError::DeviceRejected(BlockStatus::Busy))
        ),
        "device rejection visible",
    )?;
    require(queue.len() == 0, "rejected request not queued")?;
    require(device.submits() == 4, "device saw every submission")?;
    Ok(())
}

fn stack_drained(queue: &BlockQueue) -> bool {
    queue.len() == 0 && queue.has_room()
}

fn async_ordering_and_depth() -> Result<(), &'static str> {
    let device = MockDevice::new(64, 8, false);
    let mut queue = new_queue(2)?;
    let mut buffer = [0u8; SECTOR_SIZE];

    let first = allocate_request_id();
    let second = allocate_request_id();
    let third = allocate_request_id();
    let context = 0x1234usize;
    for (id, lba) in [(first, 1u64), (second, 2u64)] {
        let request = BlockRequest::new(
            id,
            lba,
            1,
            BlockOp::Read,
            buffer.as_mut_ptr(),
            SECTOR_SIZE as u32,
        )
        .with_context(context);
        queue
            .submit_at(&device, request, 10)
            .map_err(|_| "async submit failed")?;
    }
    require(queue.stats().pending == 2, "two async requests pending")?;

    let third_request = BlockRequest::new(
        third,
        3,
        1,
        BlockOp::Read,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    require(
        matches!(
            queue.submit_at(&device, third_request, 10),
            Err(BlockSubmitError::QueueFull)
        ),
        "async queue bounded",
    )?;

    device.complete(second, BlockStatus::Success, context);
    device.complete(first, BlockStatus::IoError, context);
    let completion = queue
        .poll_completion_at(&device, 10)
        .ok_or("missing second completion")?;
    require(
        completion.id == second,
        "device report order honored",
    )?;
    require(completion.status == BlockStatus::Success, "second success")?;
    require(completion.context == context, "context preserved")?;
    require(queue.len() == 1, "first completion still undrained")?;
    let completion = queue
        .poll_completion_at(&device, 10)
        .ok_or("missing first completion")?;
    require(completion.id == first, "first completion follows")?;
    require(completion.status == BlockStatus::IoError, "first error status")?;
    require(queue.stats().failed == 1, "async error counted")?;

    let request = BlockRequest::new(
        third,
        9,
        1,
        BlockOp::Write,
        buffer.as_mut_ptr(),
        SECTOR_SIZE as u32,
    );
    queue
        .submit_at(&device, request, 11)
        .map_err(|_| "slot reuse failed")?;
    device.complete(third, BlockStatus::Success, 0);
    let completion = queue
        .poll_completion_at(&device, 11)
        .ok_or("missing third completion")?;
    require(completion.status == BlockStatus::Success, "third success")?;

    device.complete(third, BlockStatus::Success, 0);
    require(
        queue.poll_completion_at(&device, 11).is_none(),
        "stale completion ignored",
    )?;
    require(
        queue.stats().unexpected_completions == 1,
        "unexpected completion counted",
    )?;
    require(
        queue.stats().pending == 0 && queue.len() == 0,
        "queue drained",
    )?;
    Ok(())
}

fn validation_checks() -> Result<(), &'static str> {
    let device = MockDevice::new(64, 8, false);
    let mut queue = new_queue(4)?;
    let mut buffer = [0u8; SECTOR_SIZE];
    let ptr = buffer.as_mut_ptr();
    let len = SECTOR_SIZE as u32;
    device.set_mode(MockMode::Immediate(BlockStatus::Success));

    let mut wide = [0u8; SECTOR_SIZE * 2];
    let wide_ptr = wide.as_mut_ptr();
    let wide_request = BlockRequest::new(
        allocate_request_id(),
        0,
        2,
        BlockOp::Read,
        wide_ptr,
        (SECTOR_SIZE * 2) as u32,
    );
    require(
        wide_request.data_ptr_for_sector(1) == wide_ptr.wrapping_add(SECTOR_SIZE),
        "sector pointer offset",
    )?;

    let cases = [
        (
            0u64,
            0u16,
            BlockOp::Read,
            ptr,
            len,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            9,
            BlockOp::Read,
            ptr,
            len,
            BlockSubmitError::InvalidRequest,
        ),
        (
            60,
            8,
            BlockOp::Read,
            ptr,
            len,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            1,
            BlockOp::Read,
            core::ptr::null_mut(),
            len,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            1,
            BlockOp::Read,
            ptr,
            len - 1,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            1,
            BlockOp::Write,
            ptr,
            len + SECTOR_SIZE as u32,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            1,
            BlockOp::Flush,
            ptr,
            len,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            0,
            BlockOp::Flush,
            core::ptr::null_mut(),
            len,
            BlockSubmitError::InvalidRequest,
        ),
        (
            0,
            0,
            BlockOp::Flush,
            core::ptr::null_mut(),
            0,
            BlockSubmitError::UnsupportedOperation,
        ),
    ];
    for (lba, sectors, operation, data, data_len, expected) in cases {
        let request = BlockRequest::new(
            allocate_request_id(),
            lba,
            sectors,
            operation,
            data,
            data_len,
        );
        require(
            expect_error(&mut queue, &device, request, 0)? == expected,
            "validation error mismatch",
        )?;
    }

    let zero_timeout = BlockRequest::new(
        allocate_request_id(),
        0,
        1,
        BlockOp::Read,
        ptr,
        len,
    )
    .with_timeout_ticks(0);
    require(
        expect_error(&mut queue, &device, zero_timeout, 0)?
            == BlockSubmitError::InvalidRequest,
        "zero timeout rejected",
    )?;

    let zero_id = BlockRequest::new(BlockRequestId(0), 0, 1, BlockOp::Read, ptr, len);
    require(
        expect_error(&mut queue, &device, zero_id, 0)?
            == BlockSubmitError::InvalidRequest,
        "zero request id rejected",
    )?;

    let duplicate = allocate_request_id();
    let first = BlockRequest::new(duplicate, 0, 1, BlockOp::Read, ptr, len);
    queue
        .submit_at(&device, first, 0)
        .map_err(|_| "valid request rejected")?;
    let second = BlockRequest::new(duplicate, 1, 1, BlockOp::Read, ptr, len);
    require(
        expect_error(&mut queue, &device, second, 0)?
            == BlockSubmitError::DuplicateId,
        "duplicate id rejected",
    )?;
    require(
        queue.poll_completion(&device).is_some(),
        "duplicate test drained",
    )?;

    let flush_device = MockDevice::new(64, 8, true);
    flush_device.set_mode(MockMode::Immediate(BlockStatus::Success));
    let flush = BlockRequest::new(
        allocate_request_id(),
        0,
        0,
        BlockOp::Flush,
        core::ptr::null_mut(),
        0,
    );
    queue
        .submit_at(&flush_device, flush, 0)
        .map_err(|_| "supported flush rejected")?;
    let completion = queue
        .poll_completion(&flush_device)
        .ok_or("missing flush completion")?;
    require(completion.status == BlockStatus::Success, "flush completion")?;
    Ok(())
}


fn cross_device_isolation() -> Result<(), &'static str> {
    let dev_a = MockDevice::new(64, 8, false);
    let dev_b = MockDevice::new(64, 8, false);
    let mut qa = new_queue(2)?;
    let mut qb = new_queue(2)?;
    let mut bufa = [0xAAu8; SECTOR_SIZE];
    let mut bufb = [0xBBu8; SECTOR_SIZE];
    let a1 = allocate_request_id();
    let b1 = allocate_request_id();
    let ra = BlockRequest::new(a1, 1, 1, BlockOp::Read, bufa.as_mut_ptr(), SECTOR_SIZE as u32).with_context(10);
    let rb = BlockRequest::new(b1, 2, 1, BlockOp::Read, bufb.as_mut_ptr(), SECTOR_SIZE as u32).with_context(20);
    qa.submit_at(&dev_a, ra, 0).map_err(|_| "cross submit a")?;
    qb.submit_at(&dev_b, rb, 0).map_err(|_| "cross submit b")?;
    dev_b.complete(b1, BlockStatus::Success, 20);
    require(qa.poll_completion_at(&dev_a, 0).is_none(), "a not completed by b")?;
    let cb = qb.poll_completion_at(&dev_b, 0).ok_or("b completion missing")?;
    require(cb.id == b1 && cb.context == 20 && cb.status == BlockStatus::Success, "b completion")?;
    dev_a.complete(a1, BlockStatus::IoError, 10);
    let ca = qa.poll_completion_at(&dev_a, 0).ok_or("a completion missing")?;
    require(ca.id == a1 && ca.context == 10 && ca.status == BlockStatus::IoError, "a completion")?;
    require(bufa[0] == 0xAA && bufb[0] == 0xBB, "buffers untouched")?;
    require(qa.len() == 0 && qb.len() == 0, "queues drained")?;
    Ok(())
}

/// Run all deterministic block I/O contract checks and print `BLOCK_IO_OK`.
pub fn run() -> Result<(), &'static str> {
    queue_limits()?;
    sync_fallback_and_depth()?;
    async_ordering_and_depth()?;
    validation_checks()?;
    cross_device_isolation()?;
    timeout::run()?;
    crate::kprintln!("BLOCK_IO_OK");
    Ok(())
}
