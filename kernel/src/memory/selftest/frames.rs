// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Frame allocator invariant checks: ownership, zeroing, double-free and
//! invalid-free rejection, exhaustion, fragmentation and contiguous boundaries.

use super::super::frame::{self, FreeError, PAGE_SIZE};
use alloc::vec::Vec;

/// True when every byte of the allocated frame at `pa` is zero.
pub(crate) fn is_zeroed(pa: u64) -> bool {
    // SAFETY: `pa` is an allocated 4 KiB frame and the direct map is active.
    let bytes = unsafe {
        core::slice::from_raw_parts(frame::phys_to_virt(pa) as *const u8, PAGE_SIZE as usize)
    };
    bytes.iter().all(|&byte| byte == 0)
}

/// Basic ownership, zeroing and rejection checks with free frames available.
pub fn basic_checks() -> Result<(), &'static str> {
    let before = frame::stats();
    let pa = frame::alloc_frame().ok_or("frames: alloc_frame failed")?;
    if pa & (PAGE_SIZE - 1) != 0 {
        return Err("frames: allocated frame is not page aligned");
    }
    if !is_zeroed(pa) {
        return Err("frames: fresh frame is not zeroed");
    }
    let after_alloc = frame::stats();
    if after_alloc.free_frames + 1 != before.free_frames {
        return Err("frames: free count did not drop by one");
    }
    if after_alloc.alloc_count != before.alloc_count + 1 {
        return Err("frames: alloc counter mismatch");
    }
    // Dirty the frame before releasing it; the next owner must see zeroes.
    // SAFETY: `pa` is owned by this test and the direct map is active.
    unsafe {
        core::ptr::write_bytes(frame::phys_to_virt(pa) as *mut u8, 0x5A, PAGE_SIZE as usize);
    }
    // SAFETY: `pa` is owned by this test and not mapped anywhere.
    unsafe {
        frame::free_frame(pa).map_err(|_| "frames: free_frame rejected owned frame")?;
    }
    let after_free = frame::stats();
    if after_free.free_frames != before.free_frames {
        return Err("frames: free count did not return");
    }
    if after_free.free_count != before.free_count + 1 {
        return Err("frames: free counter mismatch");
    }
    // SAFETY: `pa` is currently free; the allocator must reject the second free.
    if unsafe { frame::free_frame(pa) } != Err(FreeError::DoubleFree) {
        return Err("frames: double free not rejected");
    }
    let after_double = frame::stats();
    if after_double.double_free_rejections != before.double_free_rejections + 1 {
        return Err("frames: double-free rejection not counted");
    }
    if after_double.free_frames != before.free_frames {
        return Err("frames: double free changed free count");
    }
    // SAFETY: Invalid addresses are passed only to check rejection paths.
    unsafe {
        if frame::free_frame(pa + 1) != Err(FreeError::Unaligned) {
            return Err("frames: unaligned free not rejected");
        }
        if frame::free_frame(0) != Err(FreeError::Reserved) {
            return Err("frames: low-memory free not rejected");
        }
        if frame::free_frame(frame::MAX_FRAMES as u64 * PAGE_SIZE) != Err(FreeError::OutOfRange) {
            return Err("frames: out-of-range free not rejected");
        }
    }
    let after_invalid = frame::stats();
    if after_invalid.invalid_free_rejections != before.invalid_free_rejections + 3 {
        return Err("frames: invalid-free rejections not counted");
    }
    if after_invalid.free_frames != before.free_frames {
        return Err("frames: rejected frees changed free count");
    }
    // DMA zone limit: no usable frame exists below the low-memory reservation,
    // and every frame of this target is inside the 32-bit DMA window.
    if frame::alloc_frame_below(PAGE_SIZE).is_some() {
        return Err("frames: allocated below the low-memory reservation");
    }
    let dma = frame::alloc_frame_below(0x1_0000_0000)
        .ok_or("frames: DMA32 allocation failed")?;
    if dma >= 0x1_0000_0000 {
        return Err("frames: DMA32 allocation above the limit");
    }
    // SAFETY: `dma` was allocated here and is not mapped anywhere.
    unsafe {
        frame::free_frame(dma).map_err(|_| "frames: DMA32 free rejected")?;
    }
    Ok(())
}

/// Exhaustion checks: zeroing on reuse, fragmentation, contiguous allocation
/// boundaries and successful contiguous reservations.
///
/// Precondition: `free_frames() == 0` and `pool` holds every non-heap frame.
/// Postcondition: `free_frames() == 0` and `pool.len()` is unchanged.
pub fn exhausted_checks(pool: &mut Vec<u64>) -> Result<(), &'static str> {
    let original_len = pool.len();
    if original_len < 4 {
        return Err("frames: exhaustion pool too small");
    }
    pool.sort_unstable();

    // 1. Zeroing: free the sole frame, reallocate it and verify it is cleared.
    let pa = pool.pop().ok_or("frames: empty pool")?;
    // SAFETY: `pa` is owned by this test and not mapped.
    unsafe {
        core::ptr::write_bytes(frame::phys_to_virt(pa) as *mut u8, 0xA5, PAGE_SIZE as usize);
    }
    // SAFETY: `pa` is owned by this test and not mapped.
    unsafe {
        frame::free_frame(pa).map_err(|_| "frames: zeroing free rejected")?;
    }
    if frame::free_frames() != 1 {
        return Err("frames: expected exactly one free frame");
    }
    let reallocated = frame::alloc_frame().ok_or("frames: sole frame realloc failed")?;
    if reallocated != pa {
        return Err("frames: sole free frame not reused");
    }
    if !is_zeroed(pa) {
        return Err("frames: reallocated frame not zeroed");
    }
    pool.push(reallocated);
    if frame::free_frames() != 0 {
        return Err("frames: zeroing test left free frames");
    }

    // 2. Fragmentation: two non-adjacent free frames cannot satisfy a
    //    contiguous request of two, but single reservations and allocations
    //    still succeed; boundary counts are rejected.
    let a = pool.remove(0);
    let b = pool.pop().ok_or("frames: pool lost frames")?;
    if a.abs_diff(b) == PAGE_SIZE {
        return Err("frames: non-adjacent pair was adjacent");
    }
    // SAFETY: `a` and `b` were owned by this test and are unmapped.
    unsafe {
        frame::free_frame(a).map_err(|_| "frames: fragmentation free a")?;
        frame::free_frame(b).map_err(|_| "frames: fragmentation free b")?;
    }
    if frame::free_frames() != 2 {
        return Err("frames: fragmentation setup free count");
    }
    let before_frag = frame::stats();
    if frame::reserve_contiguous(0).is_some() {
        return Err("frames: contiguous zero count accepted");
    }
    if frame::reserve_contiguous(frame::MAX_FRAMES + 1).is_some() {
        return Err("frames: contiguous count above bitmap accepted");
    }
    if frame::reserve_contiguous(3).is_some() {
        return Err("frames: contiguous count above free accepted");
    }
    if frame::reserve_contiguous(2).is_some() {
        return Err("frames: fragmented contiguous pair accepted");
    }
    let Some(single) = frame::reserve_contiguous(1) else {
        return Err("frames: contiguous single reservation failed");
    };
    if single != a && single != b {
        return Err("frames: contiguous single returned unexpected frame");
    }
    let after_frag = frame::stats();
    if after_frag.contiguous_failures != before_frag.contiguous_failures + 4 {
        return Err("frames: contiguous failure counter mismatch");
    }
    if after_frag.contiguous_reservations != before_frag.contiguous_reservations + 1 {
        return Err("frames: contiguous success counter mismatch");
    }
    let other = frame::alloc_frame().ok_or("frames: remaining frame alloc failed")?;
    if other == single || (other != a && other != b) {
        return Err("frames: remaining free frame mismatch");
    }
    pool.push(single);
    pool.push(other);
    if frame::free_frames() != 0 {
        return Err("frames: fragmentation test left free frames");
    }

    // 3. Contiguous success: an adjacent pair is returned at the lower PA.
    pool.sort_unstable();
    let mut adjacent = None;
    for i in 0..pool.len().saturating_sub(1) {
        if pool[i + 1] == pool[i] + PAGE_SIZE {
            adjacent = Some(i);
            break;
        }
    }
    let index = adjacent.ok_or("frames: no adjacent free pair found")?;
    let low = pool.remove(index);
    let high = pool.remove(index);
    // SAFETY: Both frames were owned by this test and are unmapped.
    unsafe {
        frame::free_frame(low).map_err(|_| "frames: adjacent free low")?;
        frame::free_frame(high).map_err(|_| "frames: adjacent free high")?;
    }
    let before_contig = frame::stats();
    let Some(base) = frame::reserve_contiguous(2) else {
        return Err("frames: adjacent pair reservation failed");
    };
    if base != low {
        return Err("frames: contiguous reservation returned wrong base");
    }
    let after_contig = frame::stats();
    if after_contig.contiguous_reservations != before_contig.contiguous_reservations + 1 {
        return Err("frames: contiguous success not counted");
    }
    pool.push(low);
    pool.push(high);
    if frame::free_frames() != 0 {
        return Err("frames: contiguous success left free frames");
    }
    if pool.len() != original_len {
        return Err("frames: pool length not restored");
    }
    Ok(())
}
