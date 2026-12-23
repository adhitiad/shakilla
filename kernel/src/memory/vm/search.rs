// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Gap search over a VMA list plus the live page tables.

use super::{align_up, VmArea};
use crate::memory::paging::AddressSpace;

/// Find the first range of `size` bytes inside `[start, end)` aligned to
/// `step` that is free both in the VMA list and in the page tables.
///
/// Both views are required: a reserved-but-uncommitted area has no page-table
/// entry, so page-table presence alone would hand the same range out twice.
pub(super) fn find_gap(
    areas: &[VmArea],
    space: &AddressSpace,
    start: u64,
    end: u64,
    size: u64,
    step: u64,
) -> Option<u64> {
    if size == 0 || step == 0 {
        return None;
    }
    let mut candidate = start;
    while candidate.checked_add(size)? <= end {
        match areas
            .iter()
            .find(|area| area.base < candidate + size && candidate < area.end())
        {
            Some(area) => {
                // Skip the whole overlapping area; the next candidate is the
                // first aligned address at or after its end.
                candidate = align_up(area.end(), step)?;
            }
            None => {
                if space.is_range_free(candidate, size) {
                    return Some(candidate);
                }
                candidate = candidate.checked_add(step)?;
            }
        }
    }
    None
}
