// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Stack and guard-page policy (TASK-14).
//!
//! Every user stack is a downward-growing committed range with a reserved
//! guard region below it. The guard owns the addresses but maps no page, so a
//! fault there is distinguishable from a demand-zero fault by looking up the
//! VMA kind. Growth is only allowed inside an explicitly declared maximum
//! size; with the current layouts every stack is fully committed and the
//! guard is a hard bound.

use super::PAGE_SIZE;

/// Reserved (never mapped until grown) guard region below every stack.
pub const STACK_GUARD_SIZE: u64 = 0x10000;

/// Classification of an address inside a stack's declared bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackFault {
    /// Address is in the guard region: growth candidate or overflow.
    Guard,
    /// Address is inside the committed stack range.
    Committed,
}

/// Declared bounds of one user stack.
#[derive(Debug, Clone, Copy)]
pub struct StackBounds {
    guard_base: u64,
    stack_base: u64,
    stack_top: u64,
    max_size: u64,
}

impl StackBounds {
    /// Build the bounds for a stack occupying `[stack_top - stack_size,
    /// stack_top)` that may grow to `max_size` bytes in total.
    ///
    /// Returns `None` when the sizes are zero, exceed the available address
    /// room, or the maximum would grow past the guard region.
    pub fn new(stack_top: u64, stack_size: u64, max_size: u64) -> Option<Self> {
        if stack_size == 0 || max_size < stack_size {
            return None;
        }
        let stack_base = stack_top.checked_sub(stack_size)?;
        let guard_base = stack_base.checked_sub(STACK_GUARD_SIZE)?;
        // Growth may consume the guard but never pass below it.
        if max_size > stack_top.checked_sub(guard_base)? {
            return None;
        }
        Some(Self {
            guard_base,
            stack_base,
            stack_top,
            max_size,
        })
    }

    pub fn guard_base(&self) -> u64 {
        self.guard_base
    }

    pub fn stack_base(&self) -> u64 {
        self.stack_base
    }

    pub fn stack_top(&self) -> u64 {
        self.stack_top
    }

    /// Classify a fault address against these bounds.
    pub fn classify(&self, address: u64) -> Option<StackFault> {
        if (self.guard_base..self.stack_base).contains(&address) {
            Some(StackFault::Guard)
        } else if (self.stack_base..self.stack_top).contains(&address) {
            Some(StackFault::Committed)
        } else {
            None
        }
    }

    /// True when the stack may grow down to `address`: the address stays above
    /// the guard base and the resulting size is within `max_size`.
    pub fn may_grow_to(&self, address: u64) -> bool {
        if address < self.guard_base || address >= self.stack_base {
            return false;
        }
        let page = address & !(PAGE_SIZE - 1);
        match self.stack_top.checked_sub(page) {
            Some(used) => used <= self.max_size,
            None => false,
        }
    }
}
