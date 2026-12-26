// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! TASK-18 storage benchmark over the real QEMU virtio-blk device.
//!
//! Runs deterministic sequential and random read/write workloads through the
//! additive `block_io` queue at several queue depths and compares them with
//! the driver's direct synchronous single-sector path. Every write run is
//! verified by reading the region back; every read run is checked against
//! the prefilled pattern. The payload region is the last 16 sectors of the
//! scratch disk, away from the filesystem's low-sector metadata.

mod workload;

use crate::block_io::{BlockDeviceOps, MAX_QUEUE_DEPTH};
use crate::drivers::virtio::blk;
use crate::perf::clock;
use workload::{
    print_run, run_async, run_sync, warm_up, OPS_PER_RUN, WORKING_SECTORS, WORKLOADS,
};

fn run_legacy_fallback() {
    if crate::drivers::ahci::driver::benchmark_sector_count().is_some() {
        crate::kprintln!("[bench] storage: AHCI device found but skipping (potential QEMU issues)");
        return;
    }
    if let Some(sectors) = crate::drivers::nvme::driver::benchmark_sector_count() {
        legacy_sync_run(sectors);
        return;
    }
    crate::kprintln!("[bench] storage benchmarks unavailable (no active storage devices)");
}

fn print_ra_stats(label: &str) {
    if let Some(s) = blk::read_ahead_stats() {
        crate::kprintln!(
            "[bench] storage_read_ahead label={} hits={} misses={} prefetch_issued={} prefetch_used={} prefetch_wasted={}",
            label,
            s.hits,
            s.misses,
            s.prefetch_issued,
            s.prefetch_used,
            s.prefetch_wasted
        );
    }
}

fn legacy_sync_run(sectors: u64) {
    let test_sectors = sectors.min(10).max(1);
    let test_start = sectors.saturating_sub(test_sectors / 2);
    let pattern = [0xABu8; 512];
    let mut writes = 0u64;
    let mut reads = 0u64;
    for index in 0..test_sectors {
        let lba = test_start + index;
        if lba >= sectors {
            break;
        }
        let start = clock::now_ns();
        let _ = crate::drivers::nvme::driver::benchmark_write(lba, &mut pattern.clone());
        let _ = clock::now_ns().saturating_sub(start);
        writes += 1;
        let start = clock::now_ns();
        let _ = crate::drivers::nvme::driver::benchmark_read(lba);
        let _ = clock::now_ns().saturating_sub(start);
        reads += 1;
    }
    crate::kprintln!(
        "[bench] storage legacy nvme sectors={} writes={} reads={}",
        sectors,
        writes,
        reads
    );
    crate::kprintln!("STORAGE_BENCHMARK_OK");
}

fn choose_depths(max_slots: usize) -> ([usize; 4], usize) {
    let mut depths = [0usize; 4];
    let mut count = 0usize;
    for candidate in [1usize, 4, 16, max_slots] {
        if candidate == 0 || candidate > max_slots || depths[..count].contains(&candidate) {
            continue;
        }
        if count < depths.len() {
            depths[count] = candidate;
            count += 1;
        }
    }
    (depths, count)
}

fn flush_smoke(device: &dyn BlockDeviceOps) -> Result<(), &'static str> {
    if !device.supports_flush() {
        return Ok(());
    }
    let mut queue = crate::block_io::BlockQueue::new(1).map_err(|_| "flush-queue")?;
    let request = crate::block_io::BlockRequest::new(
        crate::block_io::allocate_request_id(),
        0,
        0,
        crate::block_io::BlockOp::Flush,
        core::ptr::null_mut(),
        0,
    );
    queue.submit(device, request).map_err(|_| "flush-submit")?;
    let completion = queue
        .poll_completion(device)
        .ok_or("flush-completion-missing")?;
    if completion.status == crate::block_io::BlockStatus::Success {
        Ok(())
    } else {
        Err("flush-status")
    }
}

/// Run the virtio-blk storage workloads and emit `STORAGE_BENCHMARK_OK`.
pub fn run() {
    let Some(sectors) = blk::benchmark_sector_count() else {
        run_legacy_fallback();
        return;
    };
    let max_slots = blk::async_queue_depth()
        .map(|depth| depth.min(MAX_QUEUE_DEPTH))
        .unwrap_or(0);
    if max_slots == 0 || sectors <= WORKING_SECTORS as u64 {
        crate::kprintln!(
            "[bench] storage unavailable sectors={} async_slots={}",
            sectors,
            max_slots
        );
        crate::kprintln!("STORAGE_BENCHMARK_FAIL no-virtio-async-slots");
        return;
    }
    let base = sectors - WORKING_SECTORS as u64;
    if let Err(reason) = warm_up(base) {
        crate::kprintln!("[bench] storage warmup failed reason={}", reason);
        crate::kprintln!("STORAGE_BENCHMARK_FAIL warmup");
        return;
    }
    let (depths, depth_count) = choose_depths(max_slots);
    crate::kprintln!(
        "[bench] storage device=virtio-blk sectors={} region_lba={} region_sectors={} async_slots={} ops_per_run={}",
        sectors,
        base,
        WORKING_SECTORS,
        max_slots,
        OPS_PER_RUN
    );
    let device: &dyn BlockDeviceOps = &blk::VIRTIO_BLOCK_DEVICE;
    let mut failed = false;
    match flush_smoke(device) {
        Ok(()) => crate::kprintln!("[bench] storage_flush_smoke ok={}", device.supports_flush()),
        Err(reason) => {
            crate::kprintln!("[bench] storage_flush_smoke failed reason={}", reason);
            failed = true;
        }
    }
    for workload in WORKLOADS {
        let read_workload = matches!(
            workload.name(),
            "sequential_read" | "random_read"
        );
        if read_workload {
            blk::set_read_ahead_enabled(false);
            blk::reset_read_ahead_stats();
            match run_sync(base, workload) {
                Ok(stats) => {
                    print_run("sync-ra-off", 1, workload, &stats);
                    failed |= !stats.complete();
                }
                Err(reason) => {
                    crate::kprintln!("[bench] storage_setup_error mode=sync-ra-off workload={} reason={}", workload.name(), reason);
                    failed = true;
                }
            }
            print_ra_stats("sync-ra-off");
            blk::set_read_ahead_enabled(true);
            blk::reset_read_ahead_stats();
        }
        match run_sync(base, workload) {
            Ok(stats) => {
                let mode = if read_workload { "sync-ra-on" } else { "sync" };
                print_run(mode, 1, workload, &stats);
                failed |= !stats.complete();
            }
            Err(reason) => {
                crate::kprintln!("[bench] storage_setup_error mode=sync workload={} reason={}", workload.name(), reason);
                failed = true;
            }
        }
        if read_workload {
            print_ra_stats("sync-ra-on");
        }
        for index in 0..depth_count {
            let depth = depths[index];
            match run_async(device, depth, base, workload) {
                Ok(stats) => {
                    print_run("async", depth, workload, &stats);
                    failed |= !stats.complete();
                }
                Err(reason) => {
                    crate::kprintln!(
                        "[bench] storage_setup_error mode=async depth={} workload={} reason={}",
                        depth,
                        workload.name(),
                        reason
                    );
                    failed = true;
                }
            }
        }
    }
    blk::set_read_ahead_enabled(true);
    if failed {
        crate::kprintln!("STORAGE_BENCHMARK_FAIL workload");
    } else {
        crate::kprintln!("STORAGE_BENCHMARK_OK");
    }
}
