// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Scripted mock block device for the deterministic queue self-test.

use crate::block_io::{
    BlockCompletion, BlockDeviceOps, BlockRequest, BlockRequestId, BlockStatus, BlockSubmit,
};
use core::cell::RefCell;

const MOCK_QUEUE_SLOTS: usize = 32;

/// How the mock answers a submission.
#[derive(Clone, Copy)]
pub(super) enum MockMode {
    /// Accept the request and wait for an explicit `complete` call.
    Async,
    /// Complete immediately with the given status.
    Immediate(BlockStatus),
    /// Reject immediately with the given status.
    Reject(BlockStatus),
}

struct MockState {
    capacity: u64,
    max_transfer: u16,
    flush: bool,
    mode: MockMode,
    cancel_ok: bool,
    reset_ok: bool,
    submits: u32,
    cancels: u32,
    resets: u32,
    completions: [Option<BlockCompletion>; MOCK_QUEUE_SLOTS],
    head: usize,
    tail: usize,
    count: usize,
}

/// In-memory block device with controllable completion and error behavior.
pub(super) struct MockDevice {
    state: RefCell<MockState>,
}

impl MockDevice {
    /// Create a device with the given limits and modes.
    pub(super) fn new(capacity: u64, max_transfer: u16, flush: bool) -> Self {
        Self {
            state: RefCell::new(MockState {
                capacity,
                max_transfer,
                flush,
                mode: MockMode::Async,
                cancel_ok: false,
                reset_ok: false,
                submits: 0,
                cancels: 0,
                resets: 0,
                completions: [None; MOCK_QUEUE_SLOTS],
                head: 0,
                tail: 0,
                count: 0,
            }),
        }
    }

    /// Select how future submissions are answered.
    pub(super) fn set_mode(&self, mode: MockMode) {
        self.state.borrow_mut().mode = mode;
    }

    /// Allow or refuse cancellation requests.
    pub(super) fn set_cancel_ok(&self, ok: bool) {
        self.state.borrow_mut().cancel_ok = ok;
    }

    /// Allow or refuse device reset requests.
    pub(super) fn set_reset_ok(&self, ok: bool) {
        self.state.borrow_mut().reset_ok = ok;
    }

    /// Queue an asynchronous completion for `id`.
    pub(super) fn complete(&self, id: BlockRequestId, status: BlockStatus, context: usize) {
        let mut state = self.state.borrow_mut();
        if state.count < MOCK_QUEUE_SLOTS {
            let slot = state.tail;
            state.completions[slot] = Some(BlockCompletion {
                id,
                status,
                context,
            });
            state.tail = (slot + 1) % MOCK_QUEUE_SLOTS;
            state.count += 1;
        }
    }

    /// Number of submit calls observed.
    pub(super) fn submits(&self) -> u32 {
        self.state.borrow().submits
    }

    /// Number of cancel calls observed.
    pub(super) fn cancels(&self) -> u32 {
        self.state.borrow().cancels
    }

    /// Number of reset calls observed.
    pub(super) fn resets(&self) -> u32 {
        self.state.borrow().resets
    }
}

impl BlockDeviceOps for MockDevice {
    fn submit(&self, _request: &BlockRequest) -> BlockSubmit {
        let mut state = self.state.borrow_mut();
        state.submits = state.submits.saturating_add(1);
        match state.mode {
            MockMode::Async => BlockSubmit::Pending,
            MockMode::Immediate(status) => BlockSubmit::Completed(status),
            MockMode::Reject(status) => BlockSubmit::Rejected(status),
        }
    }

    fn poll_completion(&self) -> Option<BlockCompletion> {
        let mut state = self.state.borrow_mut();
        if state.count == 0 {
            return None;
        }
        let slot = state.head;
        let completion = state.completions[slot];
        state.completions[slot] = None;
        state.head = (slot + 1) % MOCK_QUEUE_SLOTS;
        state.count -= 1;
        completion
    }

    fn cancel(&self, _id: BlockRequestId) -> bool {
        let mut state = self.state.borrow_mut();
        state.cancels = state.cancels.saturating_add(1);
        state.cancel_ok
    }

    fn reset(&self) -> bool {
        let mut state = self.state.borrow_mut();
        state.resets = state.resets.saturating_add(1);
        if state.reset_ok {
            state.head = 0;
            state.tail = 0;
            state.count = 0;
            true
        } else {
            false
        }
    }

    fn capacity(&self) -> u64 {
        self.state.borrow().capacity
    }

    fn max_transfer_sectors(&self) -> u16 {
        self.state.borrow().max_transfer
    }

    fn supports_flush(&self) -> bool {
        self.state.borrow().flush
    }
}
