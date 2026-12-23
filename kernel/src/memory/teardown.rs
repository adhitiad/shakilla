// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Destroy a user address space and return every frame it owns.
//!
//! Every user page table is private to the process and carries `PAGE_USER` on
//! its PML4 entry; supervisor-only entries copied from the kernel PML4 at
//! creation are shared and must be left untouched. All Shakilla user mappings
//! are 4 KiB pages created by `AddressSpace::map_new_page`, so every present
//! user leaf frame and every private page-table frame is freed bottom-up.

use super::frame::{self, phys_to_virt};
use super::paging::{ADDR_MASK, AddressSpace, PAGE_HUGE, PAGE_PRESENT, PAGE_USER};

/// Free every user frame, page table and the PML4 frame of `space`.
///
/// The caller must guarantee that no CPU has `space.root` loaded in CR3, that
/// no blocked wait or handle still references the process, and that the
/// address space has not been destroyed before (`Process::resources_released`).
pub fn destroy_space(space: &AddressSpace) {
    let root = space.root & ADDR_MASK;
    // SAFETY: `root` is the PML4 physical frame of a process address space;
    // the direct physical map is active for kernel page-table walks, and the
    // caller guarantees the space is no longer reachable from any CPU.
    unsafe {
        let pml4 = phys_to_virt(root) as *mut u64;
        for slot in 0..512 {
            let entry = *pml4.add(slot);
            if entry & PAGE_PRESENT != 0 && entry & PAGE_USER != 0 && entry & PAGE_HUGE == 0 {
                let child = entry & ADDR_MASK;
                *pml4.add(slot) = 0;
                free_level(child, 3);
                let _ = frame::free_frame(child);
            }
        }
        // Clear the root's copy of shared kernel entries too before releasing
        // the frame; shared tables themselves are never modified.
        for slot in 0..512 {
            *pml4.add(slot) = 0;
        }
        let _ = frame::free_frame(root);
    }
}

/// Walk one table at `level` (3 = PDPT, 2 = PD, 1 = PT with 4 KiB leaves)
/// and release its children and their page-table frames.
///
/// # Safety
/// `table_pa` must be a present page-table frame owned exclusively by an
/// address space that is being destroyed.
unsafe fn free_level(table_pa: u64, level: usize) {
    let table = phys_to_virt(table_pa) as *mut u64;
    for index in 0..512 {
        let entry = *table.add(index);
        if entry & PAGE_PRESENT == 0 {
            continue;
        }
        *table.add(index) = 0;
        let child = entry & ADDR_MASK;
        if level == 1 {
            let _ = frame::free_frame(child);
        } else if entry & PAGE_HUGE == 0 {
            free_level(child, level - 1);
            let _ = frame::free_frame(child);
        }
        // A huge mapping is never created by Shakilla's loader or allocator;
        // if one appears, its sub-frames are not tracked individually and are
        // left alone rather than freed by guesswork.
    }
}
