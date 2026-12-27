// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Reserve, commit, decommit, release, protect and fixed-region operations.
//!
//! Every operation is atomic from the caller's point of view: invalid ranges,
//! overlaps and mapping failures are rejected after restoring the exact
//! previous VMA list and page-table state.

use super::{
    protection_flags, search, validate_range, VmArea, VmError, VmKind, VmList, VmState,
    ALLOC_END, ALLOC_GRANULARITY, ALLOC_START, MAX_REGION,
};
use crate::memory::frame::{self, PAGE_SIZE};
use crate::memory::paging::{
    demand_zero_pending, map_demand_zero, AddressSpace, USER_LIMIT,
};
use alloc::vec::Vec;
use shakilla_abi::PAGE_NOACCESS;

/// Unmap `[base, base + size)` and return every frame it referenced to the
/// allocator. Pages that are not mapped are skipped, so the function is safe
/// on partially committed ranges and on supervisor no-access leaves.
pub fn unmap_and_free(space: &AddressSpace, base: u64, size: u64) {
    let mut offset = 0u64;
    while offset < size {
        if let Some(pa) = space.unmap_page(base + offset) {
            // SAFETY: The page was mapped in this address space and
            // `unmap_page` cleared the translation, so the frame is no longer
            // reachable from any virtual address.
            unsafe {
                let _ = frame::free_frame(pa);
            }
        }
        offset += PAGE_SIZE;
    }
}

impl VmList {
    /// Reserve `size` bytes at `base` (0 = let the allocator choose) without
    /// mapping pages. Returns the chosen base.
    pub fn reserve(
        &mut self,
        space: &AddressSpace,
        base: u64,
        size: u64,
        protect: u32,
        kind: VmKind,
    ) -> Result<u64, VmError> {
        if size == 0 || size & (PAGE_SIZE - 1) != 0 || size > MAX_REGION {
            return Err(VmError::InvalidRange);
        }
        if protection_flags(protect).is_none() {
            return Err(VmError::InvalidRange);
        }
        let base = if base == 0 {
            if !self.has_capacity(1) {
                return Err(VmError::OutOfMemory);
            }
            search::find_gap(
                &self.areas,
                space,
                ALLOC_START,
                ALLOC_END,
                size,
                ALLOC_GRANULARITY,
            )
            .ok_or(VmError::OutOfMemory)?
        } else {
            validate_range(base, size)?;
            if self.overlaps(base, size).is_some() || !space.is_range_free(base, size) {
                return Err(VmError::Conflict);
            }
            base
        };
        self.insert(VmArea {
            base,
            size,
            reservation: base,
            state: VmState::Reserved,
            protect,
            kind,
        })?;
        Ok(base)
    }

    /// Map every page of `[base, base + size)`, which must lie inside one
    /// reserved `Private` area of this list. The pages are demand-zero: the
    /// leaf entries are recorded with the requested protection and a zeroed
    /// frame is materialized on first access.
    pub fn commit(
        &mut self,
        space: &AddressSpace,
        base: u64,
        size: u64,
        protect: u32,
    ) -> Result<(), VmError> {
        validate_range(base, size)?;
        let flags = protection_flags(protect).ok_or(VmError::InvalidRange)?;
        if !self.has_capacity(2) {
            return Err(VmError::OutOfMemory);
        }
        let (first, last) = self.covered(base, size)?;
        for area in &self.areas[first..last] {
            if area.state != VmState::Reserved {
                return Err(VmError::WrongState);
            }
            if area.kind != VmKind::Private {
                return Err(VmError::WrongOrigin);
            }
        }
        // Transaction: mutate page tables first; only mutate VMA after all
        // mappings succeed. Mapping failure rolls back mapped pages only.
        let mut mapped = 0u64;
        while mapped < size {
            let va = base + mapped;
            // A reserved range must not already have a translation or marker;
            // otherwise mapping would silently overwrite someone else's page.
            if space.translate(va).is_some() || demand_zero_pending(space, va) {
                unmap_and_free(space, base, mapped);
                return Err(VmError::Conflict);
            }
            if map_demand_zero(space, va, flags).is_err() {
                unmap_and_free(space, base, mapped);
                return Err(VmError::OutOfMemory);
            }
            mapped += PAGE_SIZE;
        }
        self.split_at(base);
        self.split_at(base + size);
        let (first, last) = self.covered(base, size)?;
        debug_assert!(self.areas[first..last]
            .iter()
            .all(|a| a.state == VmState::Reserved && a.kind == VmKind::Private));
        for area in &mut self.areas[first..last] {
            area.state = VmState::Committed;
            area.protect = protect;
        }
        self.coalesce_all();
        Ok(())
    }

    /// Release the pages of `[base, base + size)` while keeping the
    /// reservation. Pages that are only reserved stay reserved.
    pub fn decommit(
        &mut self,
        space: &AddressSpace,
        base: u64,
        size: u64,
    ) -> Result<(), VmError> {
        validate_range(base, size)?;
        if !self.has_capacity(2) {
            return Err(VmError::OutOfMemory);
        }
        let (first, last) = self.covered(base, size)?;
        for area in &self.areas[first..last] {
            if area.kind != VmKind::Private {
                return Err(VmError::WrongOrigin);
            }
        }
        for area in &self.areas[first..last] {
            if area.state == VmState::Committed {
                let start = area.base.max(base);
                let end = area.end().min(base + size);
                unmap_and_free(space, start, end - start);
            }
        }
        self.split_at(base);
        self.split_at(base + size);
        let (first, last) = self.covered(base, size)?;
        for area in &mut self.areas[first..last] {
            if area.state == VmState::Committed {
                area.state = VmState::Reserved;
                area.protect = PAGE_NOACCESS;
            }
        }
        self.coalesce_all();
        Ok(())
    }

    /// Release an entire reservation. `base` must be the reservation base that
    /// `reserve` returned.
    pub fn release(&mut self, space: &AddressSpace, base: u64) -> Result<(), VmError> {
        if base == 0 || base & (PAGE_SIZE - 1) != 0 || base >= USER_LIMIT {
            return Err(VmError::InvalidRange);
        }
        let mut found = false;
        for area in self.areas.iter().filter(|area| area.reservation == base) {
            found = true;
            if area.kind != VmKind::Private {
                return Err(VmError::WrongOrigin);
            }
        }
        if !found {
            return Err(VmError::NotFound);
        }
        for area in self
            .areas
            .iter()
            .filter(|area| area.reservation == base && area.state == VmState::Committed)
        {
            unmap_and_free(space, area.base, area.size);
        }
        self.areas.retain(|area| area.reservation != base);
        Ok(())
    }

    /// Change the protection of committed pages. The range must lie inside
    /// one reservation and every covered page must be committed.
    pub fn protect(
        &mut self,
        space: &AddressSpace,
        base: u64,
        size: u64,
        protect: u32,
    ) -> Result<(), VmError> {
        validate_range(base, size)?;
        let flags = protection_flags(protect).ok_or(VmError::InvalidRange)?;
        if !self.has_capacity(2) {
            return Err(VmError::OutOfMemory);
        }
        let (first, last) = self.covered(base, size)?;
        for area in &self.areas[first..last] {
            if area.state != VmState::Committed {
                return Err(VmError::WrongState);
            }
            if area.kind != VmKind::Private {
                return Err(VmError::WrongOrigin);
            }
        }
        // Apply page by page, remembering the previous protection so a failed
        // walk restores every page already changed.
        let mut changed: Vec<(u64, u32)> = Vec::new();
        for area in &self.areas[first..last] {
            let start = area.base.max(base);
            let end = area.end().min(base + size);
            let mut va = start;
            while va < end {
                if space.protect_page(va, flags).is_err() {
                    for (done_va, old) in changed.iter().rev() {
                        if let Some(old_flags) = protection_flags(*old) {
                            let _ = space.protect_page(*done_va, old_flags);
                        }
                    }
                    return Err(VmError::PageTable);
                }
                changed.push((va, area.protect));
                va += PAGE_SIZE;
            }
        }
        self.split_at(base);
        self.split_at(base + size);
        let (first, last) = self.covered(base, size)?;
        for area in &mut self.areas[first..last] {
            area.protect = protect;
        }
        self.coalesce_all();
        Ok(())
    }

    /// Register a kernel-created region. Committed regions must already be
    /// fully mapped; reserved guard regions must not be mapped at all.
    pub fn register_fixed(
        &mut self,
        space: &AddressSpace,
        base: u64,
        size: u64,
        protect: u32,
        kind: VmKind,
        state: VmState,
    ) -> Result<(), VmError> {
        validate_range(base, size)?;
        if kind == VmKind::Private {
            return Err(VmError::WrongOrigin);
        }
        if protection_flags(protect).is_none() {
            return Err(VmError::InvalidRange);
        }
        if self.overlaps(base, size).is_some() {
            return Err(VmError::Conflict);
        }
        let mut offset = 0u64;
        while offset < size {
            let mapped = space.translate(base + offset).is_some();
            let consistent = match state {
                VmState::Committed => mapped,
                VmState::Reserved => !mapped,
            };
            if !consistent {
                return Err(VmError::Conflict);
            }
            offset += PAGE_SIZE;
        }
        self.insert(VmArea {
            base,
            size,
            reservation: base,
            state,
            protect,
            kind,
        })
    }

    /// Remove a fixed region (and any split segments of its reservation).
    /// Page tables are left untouched; callers unmap the pages themselves.
    pub fn remove_fixed(&mut self, base: u64) {
        debug_assert!(
            self.areas
                .iter()
                .all(|area| area.reservation != base || area.kind != VmKind::Private),
            "remove_fixed must not remove Private allocator regions"
        );
        self.areas.retain(|area| area.reservation != base);
    }

    /// Insert one area, keeping the list sorted, non-overlapping and coalesced.
    fn insert(&mut self, area: VmArea) -> Result<(), VmError> {
        if !self.has_capacity(1) {
            return Err(VmError::OutOfMemory);
        }
        let position = self.areas.partition_point(|other| other.base < area.base);
        if position > 0 && self.areas[position - 1].end() > area.base {
            return Err(VmError::Conflict);
        }
        if let Some(next) = self.areas.get(position) {
            if area.end() > next.base {
                return Err(VmError::Conflict);
            }
        }
        self.areas.insert(position, area);
        self.coalesce_all();
        Ok(())
    }

    /// Index range `[first, last)` of areas that fully cover `[base, end)`.
    /// Every covered area must belong to the same reservation.
    fn covered(&self, base: u64, size: u64) -> Result<(usize, usize), VmError> {
        let end = base.checked_add(size).ok_or(VmError::InvalidRange)?;
        let first = self.areas.partition_point(|area| area.end() <= base);
        let mut cursor = base;
        let mut index = first;
        let mut reservation: Option<u64> = None;
        while cursor < end {
            let area = self.areas.get(index).ok_or(VmError::NotFound)?;
            if area.base > cursor {
                return Err(VmError::NotFound);
            }
            match reservation {
                None => reservation = Some(area.reservation),
                Some(value) if value != area.reservation => return Err(VmError::WrongState),
                _ => {}
            }
            cursor = area.end().min(end);
            index += 1;
        }
        Ok((first, index))
    }

    /// Split the area containing `address` into two at that address.
    fn split_at(&mut self, address: u64) {
        let Some(index) = self
            .areas
            .iter()
            .position(|area| area.base < address && address < area.end())
        else {
            return;
        };
        let area = self.areas[index];
        let left = address - area.base;
        self.areas[index].size = left;
        self.areas.insert(
            index + 1,
            VmArea {
                base: address,
                size: area.size - left,
                ..area
            },
        );
    }

    /// Merge adjacent areas with identical reservation, state, protection and
    /// kind so region churn does not exhaust the area cap.
    fn coalesce_all(&mut self) {
        let mut index = 0;
        while index + 1 < self.areas.len() {
            let (left, right) = (self.areas[index], self.areas[index + 1]);
            let mergeable = left.end() == right.base
                && left.reservation == right.reservation
                && left.state == right.state
                && left.protect == right.protect
                && left.kind == right.kind;
            if mergeable {
                self.areas[index].size += right.size;
                self.areas.remove(index + 1);
            } else {
                index += 1;
            }
        }
    }
}
