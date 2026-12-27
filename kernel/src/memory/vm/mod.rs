// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Virtual-memory area (VMA) model for process address spaces (TASK-14).
//!
//! A [`VmArea`] is one contiguous range of user virtual address space owned by
//! a process. Areas are sorted by base address, never overlap, and carry the
//! state (reserved or committed), the Win32 protection, the reservation they
//! belong to and a kind that records who created them.
//!
//! The model separates *address-space ownership* from page-table presence:
//! a reserved range owns its addresses without having any page mapped. The
//! allocator therefore searches the VMA list (and still verifies the page
//! tables) instead of treating "no page mapped" as "address free".
//!
//! Only `Private` areas can be changed through the user allocator API.
//! Regions created by the kernel (images, stacks, TEB/PEB, trampoline) are
//! registered for ownership and overlap rules but are not releasable by a
//! user syscall.

mod manage;
mod search;
pub mod fault;
pub mod stack;

pub use manage::unmap_and_free;
pub use stack::{StackBounds, StackFault, STACK_GUARD_SIZE};

use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{
    AddressSpace, PAGE_NX, PAGE_USER, PAGE_WRITABLE, USER_LIMIT,
};
use alloc::vec::Vec;
use shakilla_abi::{
    PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY,
    PAGE_READWRITE,
};

/// Maximum number of areas tracked per process. Each area is a small record
/// stored in a `Vec`, so the cap bounds kernel-heap growth from a process that
/// churns reservations.
pub const MAX_AREAS: usize = 8192;
/// Start of the zero-based allocation search window.
pub const ALLOC_START: u64 = 0x0000_0000_7000_0000;
/// End (exclusive) of the zero-based allocation search window.
pub const ALLOC_END: u64 = 0x0000_0000_7F00_0000;
/// Alignment of zero-based allocations (Windows allocation granularity).
pub const ALLOC_GRANULARITY: u64 = 0x10000;
/// Upper bound for one allocation request.
pub const MAX_REGION: u64 = 256 * 1024 * 1024;

/// Whether the pages of an area are mapped or only the address range is owned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmState {
    /// Address range owned, no page mapped.
    Reserved,
    /// The range is owned and backed. Fixed kernel areas are fully mapped;
    /// private anonymous areas carry demand-zero markers until first access.
    Committed,
}

/// Who created an area and therefore which rules may change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmKind {
    /// Created through `NtAllocateVirtualMemory`; fully managed by the
    /// allocator (reserve/commit/decommit/release/protect).
    Private,
    /// Mapped PE image.
    Image,
    /// Usable stack pages.
    Stack,
    /// Guard region below a stack; reserved, never mapped until grown.
    Guard,
    /// Thread environment block page.
    Teb,
    /// PEB, process parameters or their string arena.
    Environment,
    /// Exception-return trampoline page.
    Trampoline,
}

/// Failure of a VMA operation. The syscall layer maps these to NTSTATUS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmError {
    /// Zero, unaligned, overflowing or out-of-range base/size.
    InvalidRange,
    /// The range overlaps an existing area or a live mapping.
    Conflict,
    /// No area covers the whole requested range.
    NotFound,
    /// Covered areas are in the wrong state or belong to several reservations.
    WrongState,
    /// The area was not created by the allocator and cannot be changed.
    WrongOrigin,
    /// Page mapping failed or the area cap was reached.
    OutOfMemory,
    /// A page-table update failed for an existing area.
    PageTable,
}

/// One contiguous virtual-memory area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmArea {
    pub base: u64,
    pub size: u64,
    /// Base of the reservation this area belongs to. Commit and decommit split
    /// one reservation into several areas that share this value.
    pub reservation: u64,
    pub state: VmState,
    /// Win32 protection constant requested for the area.
    pub protect: u32,
    pub kind: VmKind,
}

impl VmArea {
    /// Exclusive end address. Construction validates that it cannot overflow.
    #[inline]
    pub fn end(&self) -> u64 {
        self.base + self.size
    }
}

/// Aggregate view of a process VMA list for diagnostics and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmStats {
    pub areas: usize,
    /// Bytes owned without being committed (reservations and guard regions).
    pub reserved_bytes: u64,
    /// Bytes in committed areas (private demand-zero plus fixed regions).
    pub committed_bytes: u64,
    /// Committed pages that currently have a backing frame.
    pub resident_bytes: u64,
    /// Committed bytes owned by the user allocator (`Private`).
    pub private_bytes: u64,
    /// Committed bytes owned by kernel-created fixed regions.
    pub fixed_bytes: u64,
}

/// Sorted, non-overlapping list of areas of one process.
#[derive(Debug, Default)]
pub struct VmList {
    areas: Vec<VmArea>,
}

impl VmList {
    pub fn new() -> Self {
        Self { areas: Vec::new() }
    }

    /// Areas in ascending base order.
    pub fn areas(&self) -> &[VmArea] {
        &self.areas
    }

    pub fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }

    /// Drop all metadata without touching page tables. Callers must have
    /// destroyed the address space or released every committed range first.
    pub fn clear(&mut self) {
        self.areas.clear();
    }

    /// Aggregate reserved/committed/resident byte counts. Resident bytes are
    /// counted by walking the committed areas' page tables, so the call is
    /// O(committed pages) and belongs in diagnostics, not hot paths.
    ///
    /// `pinned` and `reclaimable` are not reported: DMA buffers are owned
    /// exclusively by their driver (no shared pinning yet, TASK-15) and no
    /// page-reclaim policy exists (no swap or page cache, TASK-18).
    pub fn stats(&self, space: &AddressSpace) -> VmStats {
        let mut stats = VmStats {
            areas: self.areas.len(),
            reserved_bytes: 0,
            committed_bytes: 0,
            resident_bytes: 0,
            private_bytes: 0,
            fixed_bytes: 0,
        };
        for area in &self.areas {
            match area.state {
                VmState::Reserved => stats.reserved_bytes += area.size,
                VmState::Committed => {
                    stats.committed_bytes += area.size;
                    if area.kind == VmKind::Private {
                        stats.private_bytes += area.size;
                    } else {
                        stats.fixed_bytes += area.size;
                    }
                    let mut page = area.base;
                    while page < area.end() {
                        if space.translate(page).is_some() {
                            stats.resident_bytes += PAGE_SIZE;
                        }
                        page += PAGE_SIZE;
                    }
                }
            }
        }
        stats
    }

    /// First area overlapping `[base, base + size)`, if any.
    pub fn overlaps(&self, base: u64, size: u64) -> Option<VmArea> {
        let end = base.checked_add(size)?;
        self.areas
            .iter()
            .find(|area| area.base < end && base < area.end())
            .copied()
    }

    /// True when `count` more areas can be inserted without exceeding the cap.
    pub fn has_capacity(&self, count: usize) -> bool {
        self.areas.len().saturating_add(count) <= MAX_AREAS
    }
}

/// Translate a Win32 `flProtect` value into page-table flags.
///
/// W^X: `PAGE_EXECUTE_READWRITE` is rejected for every user mapping. The PE
/// loader already rejects RWX sections; this closes the same hole on the
/// allocator/protect path. A documented exception for JIT-style memory does
/// not exist yet (TASK-25 tracks compatibility surface).
pub fn protection_flags(protect: u32) -> Option<u64> {
    let base = protect & 0xFF;
    if base == PAGE_EXECUTE_READWRITE {
        return None;
    }
    let flags = match base {
        PAGE_NOACCESS => PAGE_NX,
        PAGE_READONLY => PAGE_USER | PAGE_NX,
        PAGE_READWRITE => PAGE_USER | PAGE_WRITABLE | PAGE_NX,
        PAGE_EXECUTE => PAGE_USER,
        PAGE_EXECUTE_READ => PAGE_USER,
        PAGE_EXECUTE_READWRITE => PAGE_USER | PAGE_WRITABLE,
        _ => return None,
    };
    Some(flags)
}

/// Round `value` up to a multiple of `align` (a power of two).
#[inline]
pub fn align_up(value: u64, align: u64) -> Option<u64> {
    value.checked_add(align - 1).map(|sum| sum & !(align - 1))
}

/// Reject zero, unaligned, overflowing or out-of-user-range requests.
pub fn validate_range(base: u64, size: u64) -> Result<(), VmError> {
    if size == 0
        || base & (PAGE_SIZE - 1) != 0
        || size & (PAGE_SIZE - 1) != 0
        || base >= USER_LIMIT
    {
        return Err(VmError::InvalidRange);
    }
    match base.checked_add(size) {
        Some(end) if end <= USER_LIMIT => Ok(()),
        _ => Err(VmError::InvalidRange),
    }
}
