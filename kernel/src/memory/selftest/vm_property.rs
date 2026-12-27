// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Differential/property test of the VMA list against a small reference model
//! (TASK-14 Phase F).
//!
//! A deterministic xorshift sequence drives reserve/commit/decommit/release/
//! protect on both the real `VmList` (with real page tables) and a per-page
//! model. After every operation the model state, the area list and the
//! page-table backing must agree, and the final release must restore the exact
//! frame baseline.

use super::super::frame::{self, PAGE_SIZE};
use super::super::paging::{self, demand_zero_pending, query, AddressSpace};
use super::super::vm::{VmError, VmKind, VmList, VmState};
use shakilla_abi::{PAGE_READONLY, PAGE_READWRITE};

const PAGES: usize = 16;
const ROUNDS: usize = 200;
/// 6 TiB: inside PML4 slot 6, away from the kernel's shared regions and from
/// the other self-test windows.
const WINDOW: u64 = 0x0000_0600_0000_0000;

/// Per-page reference model: 0 free, 1 reserved, 2 committed.
struct Model {
    state: [u8; PAGES],
    reservation: [u32; PAGES],
    next_id: u32,
}

impl Model {
    fn new() -> Self {
        Self {
            state: [0; PAGES],
            reservation: [0; PAGES],
            next_id: 1,
        }
    }

    /// Reservation id shared by `count` pages starting at `first`, if any.
    fn same_reservation(&self, first: usize, count: usize) -> Option<u32> {
        let id = self.reservation[first];
        if id == 0 || !(first..first + count).all(|page| self.reservation[page] == id) {
            return None;
        }
        Some(id)
    }

    fn reserve(&mut self, first: usize, count: usize) -> bool {
        if (first..first + count).any(|page| self.state[page] != 0) {
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
        for page in first..first + count {
            self.state[page] = 1;
            self.reservation[page] = id;
        }
        true
    }

    fn commit(&mut self, first: usize, count: usize) -> bool {
        if self.same_reservation(first, count).is_none()
            || (first..first + count).any(|page| self.state[page] != 1)
        {
            return false;
        }
        for page in first..first + count {
            self.state[page] = 2;
        }
        true
    }

    fn decommit(&mut self, first: usize, count: usize) -> bool {
        if self.same_reservation(first, count).is_none() {
            return false;
        }
        for page in first..first + count {
            self.state[page] = 1;
        }
        true
    }

    fn release(&mut self, first: usize) -> bool {
        let id = self.reservation[first];
        if id == 0 || self.state[first] == 0 {
            return false;
        }
        // The reservation base is the first page carrying the id.
        if (0..first).any(|page| self.reservation[page] == id) {
            return false;
        }
        for page in 0..PAGES {
            if self.reservation[page] == id {
                self.state[page] = 0;
                self.reservation[page] = 0;
            }
        }
        true
    }

    fn protect(&mut self, first: usize, count: usize) -> bool {
        self.same_reservation(first, count).is_some()
            && (first..first + count).all(|page| self.state[page] == 2)
    }
}

fn next_random(state: &mut u64) -> u64 {
    let mut value = *state;
    value ^= value << 13;
    value ^= value >> 7;
    value ^= value << 17;
    *state = value;
    value
}

/// Compare one page of the area list and its page-table backing with the model.
fn verify(space: &AddressSpace, list: &VmList, model: &Model) -> Result<(), &'static str> {
    let mut previous_end = 0u64;
    for area in list.areas() {
        if area.size == 0
            || area.base < previous_end
            || area.end() > paging::USER_LIMIT
        {
            return Err("vm property: malformed area list");
        }
        previous_end = area.end();
    }
    for page in 0..PAGES {
        let address = WINDOW + page as u64 * PAGE_SIZE;
        let state = match list
            .areas()
            .iter()
            .find(|area| address >= area.base && address < area.end())
        {
            None => 0,
            Some(area) => match area.state {
                VmState::Reserved => 1,
                VmState::Committed => 2,
            },
        };
        if state != model.state[page] {
            return Err("vm property: page state mismatch");
        }
        let owned = query(space.root, address).is_some()
            || demand_zero_pending(space, address);
        if state == 2 && !owned {
            return Err("vm property: committed page has no backing");
        }
        if state != 2 && owned {
            return Err("vm property: unowned page has backing");
        }
    }
    Ok(())
}

/// Run the property test in `space` and verify full reclamation at the end.
pub fn run(space: &AddressSpace) -> Result<(), &'static str> {
    let baseline = frame::free_frames();
    let mut list = VmList::new();
    let mut model = Model::new();
    let mut seed: u64 = 0x5EED_1234_5678_9ABC;

    for _ in 0..ROUNDS {
        let value = next_random(&mut seed);
        let op = (value % 5) as usize;
        let first = ((value >> 8) as usize) % PAGES;
        let count = 1 + (((value >> 16) as usize) % 4).min(PAGES - first - 1);
        let base = WINDOW + first as u64 * PAGE_SIZE;
        let size = count as u64 * PAGE_SIZE;
        let (expected, actual) = match op {
            0 => (
                model.reserve(first, count),
                list.reserve(space, base, size, shakilla_abi::PAGE_READWRITE, VmKind::Private)
                    .is_ok(),
            ),
            1 => (
                model.commit(first, count),
                list.commit(space, base, size, shakilla_abi::PAGE_READWRITE)
                    .is_ok(),
            ),
            2 => (model.decommit(first, count), list.decommit(space, base, size).is_ok()),
            3 => (model.release(first), list.release(space, base).is_ok()),
            _ => (
                model.protect(first, count),
                list.protect(space, base, size, PAGE_READONLY).is_ok(),
            ),
        };
        if expected != actual {
            return Err("vm property: model and VMA list disagree");
        }
        verify(space, &list, &model)?;
    }

    // Release every remaining reservation through the real API.
    for first in 0..PAGES {
        if model.release(first) {
            list.release(space, WINDOW + first as u64 * PAGE_SIZE)
                .map_err(|_| "vm property: final release failed")?;
        }
    }
    if !list.is_empty() {
        return Err("vm property: list not empty after release");
    }
    if frame::free_frames() != baseline {
        return Err("vm property: frame baseline not restored");
    }
    merge_split_boundaries(space)?;
    Ok(())
}

fn merge_split_boundaries(space: &AddressSpace) -> Result<(), &'static str> {
    let mut list = VmList::new();
    let a = WINDOW + 0x1000_0000;
    let b = a + PAGE_SIZE;
    let c = b + PAGE_SIZE;
    // Adjacent reservations must not merge (different reservation id).
    list.reserve(space, a, PAGE_SIZE, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm merge: reserve a failed")?;
    list.reserve(space, b, PAGE_SIZE, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm merge: reserve b failed")?;
    if list.areas().len() != 2 {
        return Err("vm merge: adjacent reservations merged");
    }
    list.release(space, a).map_err(|_| "vm merge: release a failed")?;
    list.release(space, b).map_err(|_| "vm merge: release b failed")?;

    // Same reservation: split by decommit then merge by recommit.
    list.reserve(space, a, PAGE_SIZE * 2, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm merge: reserve ab failed")?;
    list.commit(space, a, PAGE_SIZE * 2, PAGE_READWRITE).map_err(|_| "vm merge: commit ab failed")?;
    if list.areas().len() != 1 {
        return Err("vm merge: contiguous same-reservation did not coalesce");
    }
    list.decommit(space, b, PAGE_SIZE).map_err(|_| "vm split: decommit middle failed")?;
    if list.areas().len() != 2 {
        return Err("vm split: decommit did not split");
    }
    list.commit(space, b, PAGE_SIZE, PAGE_READWRITE).map_err(|_| "vm split: recommit failed")?;
    if list.areas().len() != 1 {
        return Err("vm merge: recommit did not merge");
    }
    // Different protect must not merge (separate reservation for c).
    list.reserve(space, c, PAGE_SIZE, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm merge: reserve c failed")?;
    list.commit(space, c, PAGE_SIZE, PAGE_READONLY).map_err(|_| "vm merge: commit c failed")?;
    if list.areas().len() != 2 {
        return Err("vm merge: different protect/reservation merged");
    }
    // Cleanup.
    list.release(space, a).map_err(|_| "vm merge: release ab failed")?;
    list.release(space, c).map_err(|_| "vm merge: release c failed")?;
    if !list.is_empty() {
        return Err("vm merge: cleanup not empty");
    }
    Ok(())
}

/// Allocation-failure behavior while the frame allocator is exhausted:
/// reserving address space needs no frames and succeeds, committing fails
/// without leaving markers or tables, and releasing restores the list.
pub fn pressure_check(space: &AddressSpace) -> Result<(), &'static str> {
    if frame::free_frames() != 0 {
        return Err("vm: pressure check without exhaustion");
    }
    let mut list = VmList::new();
    let base = list
        .reserve(space, 0, 0x4000, PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "vm: reserve under pressure failed")?;
    if list.commit(space, base, 0x4000, PAGE_READWRITE) != Err(VmError::OutOfMemory) {
        return Err("vm: commit under pressure did not fail");
    }
    for page in 0..4 {
        if demand_zero_pending(space, base + page * frame::PAGE_SIZE) {
            return Err("vm: failed commit left markers");
        }
    }
    list.release(space, base)
        .map_err(|_| "vm: release under pressure failed")?;
    if !list.is_empty() {
        return Err("vm: pressure list not empty");
    }
    Ok(())
}
