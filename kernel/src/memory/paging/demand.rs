// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Demand-zero leaf markers (TASK-14 Phase B).
//!
//! A committed anonymous page may be owned without a backing frame. Its leaf
//! entry is then not present but carries [`PAGE_DEMAND_ZERO`] plus the
//! protection bits the owner requested. The first access materializes a
//! zeroed frame with exactly those protections. A marker is only written by
//! `VmList::commit` for private anonymous areas, so the set of eligible pages
//! is explicit.

use super::{
    read_entry, walk_user_leaf, write_entry, AddressSpace, ADDR_MASK, PAGE_DEMAND_ZERO, PAGE_HUGE,
    PAGE_NX, PAGE_PRESENT, PAGE_USER, PAGE_WRITABLE, USER_LIMIT,
};
use crate::memory::frame::{self, PAGE_SIZE};

/// Record `va` as committed-but-unbacked with the protection in `flags`.
pub fn map_demand_zero(space: &AddressSpace, va: u64, flags: u64) -> Result<(), ()> {
    let leaf_flags = (flags & !ADDR_MASK) & !PAGE_HUGE;
    space.map_leaf(va, leaf_flags | PAGE_DEMAND_ZERO)
}

/// True when `va` holds an unresolved demand-zero marker.
pub fn demand_zero_pending(space: &AddressSpace, va: u64) -> bool {
    if va & (PAGE_SIZE - 1) != 0 || va >= USER_LIMIT {
        return false;
    }
    // SAFETY: `space.root` is a valid PML4 and the direct map is active.
    unsafe {
        match walk_user_leaf(space.root, va) {
            Some((table, index)) => {
                let entry = read_entry(table, index);
                entry & PAGE_PRESENT == 0 && entry & PAGE_DEMAND_ZERO != 0
            }
            None => false,
        }
    }
}

/// Materialize `va` when it holds a demand-zero marker compatible with the
/// access (read, write, execute). Returns true when a zeroed page is now
/// mapped. Protection mismatches, present pages and non-marker entries are
/// never resolved, so a protection violation is not masked as demand-zero.
pub fn resolve_demand_zero(space: &AddressSpace, va: u64, write: bool, execute: bool) -> bool {
    if va & (PAGE_SIZE - 1) != 0 || va >= USER_LIMIT {
        return false;
    }
    // SAFETY: `space.root` is a valid PML4 and the direct map is active.
    unsafe {
        let Some((table, index)) = walk_user_leaf(space.root, va) else {
            return false;
        };
        let entry = read_entry(table, index);
        if entry & PAGE_PRESENT != 0 || entry & PAGE_DEMAND_ZERO == 0 {
            return false;
        }
        // Only user-accessible pages may be materialized from a fault: a
        // PAGE_NOACCESS marker stays inaccessible.
        if entry & PAGE_USER == 0 {
            return false;
        }
        if write && entry & PAGE_WRITABLE == 0 {
            return false;
        }
        if execute && entry & PAGE_NX != 0 {
            return false;
        }
        let Some(frame) = frame::alloc_frame() else {
            return false;
        };
        let protection = (entry & !ADDR_MASK) & !PAGE_DEMAND_ZERO;
        write_entry(table, index, (frame & ADDR_MASK) | protection | PAGE_PRESENT);
    }
    // Only the address space loaded in CR3 can have its TLB entry invalidated
    // here; resolving a page in another space (for example a child process
    // being set up) is correct without it.
    if space.root == crate::arch::read_cr3() & ADDR_MASK {
        crate::arch::invlpg(va);
    }
    true
}

/// [`resolve_demand_zero`] for the address space currently loaded in CR3.
pub fn resolve_demand_zero_current(va: u64, write: bool, execute: bool) -> bool {
    let space = AddressSpace {
        root: crate::arch::read_cr3() & ADDR_MASK,
    };
    resolve_demand_zero(&space, va, write, execute)
}
