// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Boot-time memory-management invariant and stress self-test (TASK-10).
//!
//! Runs once after the frame allocator, kernel heap and EFER.NXE are ready,
//! before any user process exists. Every phase restores the exact free-frame
//! count it started with; the only lasting effects are the diagnostic
//! counters in [`super::frame::stats`]. Failures return a static check name
//! that `kernel_main` prints as `MEM_SELFTEST_FAIL` before exiting QEMU.

mod bench;
mod frames;
mod paging;
mod vm;
mod vm_property;

use super::{frame, paging as paging_api};
use alloc::vec::Vec;

/// Run every memory invariant and stress check. Returns the first failing
/// check name, or `Ok(())` when the baseline frame accounting is restored.
pub fn run() -> Result<(), &'static str> {
    super::fastmem::run_selftest()?;
    super::fastmem::run_benchmark();
    frames::basic_checks()?;
    paging::isolation_and_permissions()?;
    paging::user_copy_revalidates_mid_range()?;
    vm::region_semantics()?;
    bench::run()?;

    let baseline = frame::stats();
    let kernel_root = crate::arch::read_cr3();
    let space = paging_api::AddressSpace::new(kernel_root)
        .ok_or("selftest: address space allocation failed")?;

    let mut pool: Vec<u64> = Vec::new();
    let exhaust_start = crate::arch::rdtsc();
    while let Some(pa) = frame::alloc_frame() {
        pool.push(pa);
    }
    let exhaust = crate::arch::rdtsc() - exhaust_start;
    crate::kprintln!(
        "[bench] frame exhaustion alloc={} cyc/frame ({} frames)",
        exhaust / (pool.len().max(1) as u64),
        pool.len()
    );
    if frame::free_frames() != 0 {
        return Err("selftest: allocator not exhausted");
    }
    let failures_before = frame::stats().alloc_failures;
    if frame::alloc_frame().is_some() {
        return Err("selftest: alloc succeeded while exhausted");
    }
    if frame::stats().alloc_failures != failures_before + 1 {
        return Err("selftest: alloc failure not counted");
    }
    vm_property::pressure_check(&space)?;

    frames::exhausted_checks(&mut pool)?;
    if frame::free_frames() != 0 {
        return Err("selftest: exhaustion state not restored");
    }

    paging::rollback_under_pressure(&space, &mut pool)?;

    for pa in pool.drain(..) {
        // SAFETY: Every frame in the pool was allocated by this self-test and
        // is not mapped anywhere; the pool is emptied here.
        unsafe {
            frame::free_frame(pa).map_err(|_| "selftest: freeing pool frame rejected")?;
        }
    }
    let restored = frame::stats();
    if restored.free_frames != baseline.free_frames
        || restored.used_frames != baseline.used_frames
    {
        return Err("selftest: baseline frame accounting not restored");
    }

    paging::lifecycle_stress(baseline.free_frames)?;
    let final_stats = frame::stats();
    if final_stats.free_frames != baseline.free_frames
        || final_stats.used_frames != baseline.used_frames
    {
        return Err("selftest: frame accounting drifted");
    }
    Ok(())
}
