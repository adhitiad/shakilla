// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Boot allocator micro-benchmarks recorded for the TASK-14 allocator and
//! kernel-heap decisions (Phase C).
//!
//! Cycle counts come from the timestamp counter under QEMU and are only
//! meaningful as relative costs within one run; they are printed as `[bench]`
//! lines and summarized in the Phase C decision note.

use super::super::{frame, heap};
use core::alloc::Layout;

const LATENCY_FRAMES: usize = 256;
const CONTIGUOUS_FRAMES: usize = 1024;
const HEAP_ROUNDS: usize = 128;

fn cycles_per(total: u64, count: usize) -> u64 {
    total / (count.max(1) as u64)
}

/// Run every benchmark and verify that frame and heap capacity are restored.
pub fn run() -> Result<(), &'static str> {
    let frame_baseline = frame::free_frames();
    let heap_baseline = heap::stats().free_bytes;
    frame_latency()?;
    contiguous_cost()?;
    reclamation_cost()?;
    heap_latency()?;
    heap_fragmentation()?;
    if frame::free_frames() != frame_baseline {
        return Err("bench: frame baseline drifted");
    }
    if heap::stats().free_bytes != heap_baseline {
        return Err("bench: heap baseline drifted");
    }
    Ok(())
}

/// Cost of one 4 KiB frame allocation (bitmap scan plus zeroing) and free.
fn frame_latency() -> Result<(), &'static str> {
    let mut frames = [0u64; LATENCY_FRAMES];
    let start = crate::arch::rdtsc();
    for slot in frames.iter_mut() {
        *slot = frame::alloc_frame().ok_or("bench: frame allocation failed")?;
    }
    let alloc = crate::arch::rdtsc() - start;
    let start = crate::arch::rdtsc();
    for pa in frames {
        // SAFETY: allocated above and not mapped anywhere.
        unsafe {
            frame::free_frame(pa).map_err(|_| "bench: frame free rejected")?;
        }
    }
    let free = crate::arch::rdtsc() - start;
    crate::kprintln!(
        "[bench] frame alloc={} cyc/frame free={} cyc/frame ({} frames)",
        cycles_per(alloc, LATENCY_FRAMES),
        cycles_per(free, LATENCY_FRAMES),
        LATENCY_FRAMES
    );
    Ok(())
}

/// Cost of the linear contiguous scan used at boot for the kernel heap.
fn contiguous_cost() -> Result<(), &'static str> {
    let start = crate::arch::rdtsc();
    let block = frame::reserve_contiguous(CONTIGUOUS_FRAMES)
        .ok_or("bench: contiguous reservation failed")?;
    let reserve = crate::arch::rdtsc() - start;
    let start = crate::arch::rdtsc();
    for index in 0..CONTIGUOUS_FRAMES {
        // SAFETY: reserved above and never mapped.
        unsafe {
            frame::free_frame(block + index as u64 * frame::PAGE_SIZE)
                .map_err(|_| "bench: contiguous free rejected")?;
        }
    }
    let free = crate::arch::rdtsc() - start;
    crate::kprintln!(
        "[bench] contiguous reserve={} cyc free={} cyc ({} frames)",
        reserve,
        free,
        CONTIGUOUS_FRAMES
    );
    Ok(())
}

/// Cost of releasing a committed region: unmap leaves, reclaim the emptied
/// tables and drop the reservation.
fn reclamation_cost() -> Result<(), &'static str> {
    use super::super::paging::{resolve_demand_zero, AddressSpace, ADDR_MASK};
    use super::super::teardown;
    use super::super::vm::{VmKind, VmList};

    const PAGES: u64 = 1024; // 4 MiB
    let space = AddressSpace::new(crate::arch::read_cr3() & ADDR_MASK)
        .ok_or("bench: reclamation space failed")?;
    let mut list = VmList::new();
    let size = PAGES * frame::PAGE_SIZE;
    let base = list
        .reserve(&space, 0, size, shakilla_abi::PAGE_READWRITE, VmKind::Private)
        .map_err(|_| "bench: reclamation reserve failed")?;
    list.commit(&space, base, size, shakilla_abi::PAGE_READWRITE)
        .map_err(|_| "bench: reclamation commit failed")?;
    for index in (0..PAGES).step_by(2) {
        if !resolve_demand_zero(&space, base + index * frame::PAGE_SIZE, false, false) {
            return Err("bench: reclamation touch failed");
        }
    }
    let start = crate::arch::rdtsc();
    list.release(&space, base)
        .map_err(|_| "bench: reclamation release failed")?;
    let cycles = crate::arch::rdtsc() - start;
    teardown::destroy_space(&space);
    crate::kprintln!(
        "[bench] reclamation release={} cyc ({} pages, half resident)",
        cycles,
        PAGES
    );
    Ok(())
}

/// Kernel-heap allocation cost per size class.
fn heap_latency() -> Result<(), &'static str> {
    for size in [16usize, 64, 256, 1024, 4096] {
        let layout = Layout::from_size_align(size, 8).map_err(|_| "bench: bad layout")?;
        let mut blocks = [core::ptr::null_mut(); HEAP_ROUNDS];
        let start = crate::arch::rdtsc();
        for slot in blocks.iter_mut() {
            // SAFETY: the layout has a non-zero size.
            *slot = unsafe { alloc::alloc::alloc(layout) };
            if slot.is_null() {
                return Err("bench: heap allocation failed");
            }
        }
        let alloc = crate::arch::rdtsc() - start;
        for block in blocks {
            // SAFETY: allocated above with the same layout.
            unsafe { alloc::alloc::dealloc(block, layout) };
        }
        crate::kprintln!(
            "[bench] heap size={} alloc={} cyc ({} blocks)",
            size,
            cycles_per(alloc, HEAP_ROUNDS),
            HEAP_ROUNDS
        );
    }
    Ok(())
}

/// How many larger blocks still fit after releasing every other small block:
/// a direct view of free-list fragmentation.
fn heap_fragmentation() -> Result<(), &'static str> {
    const SMALL: usize = 512;
    const SMALL_SIZE: usize = 64;
    const LARGE_SIZE: usize = 128;
    let small_layout =
        Layout::from_size_align(SMALL_SIZE, 8).map_err(|_| "bench: bad layout")?;
    let large_layout =
        Layout::from_size_align(LARGE_SIZE, 8).map_err(|_| "bench: bad layout")?;
    let mut blocks = [core::ptr::null_mut(); SMALL];
    for slot in blocks.iter_mut() {
        // SAFETY: the layout has a non-zero size.
        *slot = unsafe { alloc::alloc::alloc(small_layout) };
        if slot.is_null() {
            return Err("bench: fragmentation allocation failed");
        }
    }
    for index in (0..SMALL).step_by(2) {
        // SAFETY: allocated above with the same layout.
        unsafe { alloc::alloc::dealloc(blocks[index], small_layout) };
        blocks[index] = core::ptr::null_mut();
    }
    let mut large_blocks = [core::ptr::null_mut(); SMALL / 2];
    let mut large_count = 0usize;
    for slot in large_blocks.iter_mut() {
        // SAFETY: the layout has a non-zero size.
        let block = unsafe { alloc::alloc::alloc(large_layout) };
        if block.is_null() {
            break;
        }
        *slot = block;
        large_count += 1;
    }
    for block in large_blocks {
        if !block.is_null() {
            // SAFETY: allocated above with the same layout.
            unsafe { alloc::alloc::dealloc(block, large_layout) };
        }
    }
    for block in blocks {
        if !block.is_null() {
            // SAFETY: still allocated with the same layout.
            unsafe { alloc::alloc::dealloc(block, small_layout) };
        }
    }
    crate::kprintln!(
        "[bench] heap fragmentation: {}/{} large blocks fit after releasing every other {}-byte block",
        large_count,
        SMALL / 2,
        SMALL_SIZE
    );
    Ok(())
}
