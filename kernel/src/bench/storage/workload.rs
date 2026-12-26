// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Storage workload runners for the synchronous driver path and the
//! asynchronous `block_io` queue.

use crate::block_io::{
    allocate_request_id, BlockDeviceOps, BlockOp, BlockQueue, BlockRequest, BlockStatus,
    MAX_QUEUE_DEPTH, SECTOR_SIZE,
};
use crate::drivers::virtio::blk;
use crate::perf::clock;

pub(super) const WORKING_SECTORS: usize = 16;
pub(super) const OPS_PER_RUN: usize = 32;
const REQUEST_TIMEOUT_TICKS: u64 = 100;
const RUN_TIMEOUT_NS: u64 = 5_000_000_000;
const READ_SEED: u32 = 0x00C0_FFEE;
const WARMUP_OPS: usize = 4;

pub(super) const WORKLOADS: [Workload; 5] = [
    Workload::SequentialRead,
    Workload::SequentialWrite,
    Workload::RandomRead,
    Workload::RandomWrite,
    Workload::MixedReadWrite,
];

#[derive(Clone, Copy)]
pub(super) enum Workload {
    SequentialRead,
    SequentialWrite,
    RandomRead,
    RandomWrite,
    MixedReadWrite,
}

impl Workload {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::SequentialRead => "sequential_read",
            Self::SequentialWrite => "sequential_write",
            Self::RandomRead => "random_read",
            Self::RandomWrite => "random_write",
            Self::MixedReadWrite => "mixed_read_write",
        }
    }

    fn is_read(self) -> bool {
        matches!(self, Self::SequentialRead | Self::RandomRead)
    }

    fn is_write(self) -> bool {
        matches!(self, Self::SequentialWrite | Self::RandomWrite)
    }

    fn is_mixed(self) -> bool {
        matches!(self, Self::MixedReadWrite)
    }

    fn is_random(self) -> bool {
        matches!(self, Self::RandomRead | Self::RandomWrite | Self::MixedReadWrite)
    }
}

pub(super) struct RunStats {
    ops: u64,
    ok: u64,
    errors: u64,
    total_ns: u64,
    latency_sum_ns: u64,
    latency_min_ns: u64,
    latency_max_ns: u64,
    latency_count: u64,
}

impl RunStats {
    fn new() -> Self {
        Self {
            ops: 0,
            ok: 0,
            errors: 0,
            total_ns: 0,
            latency_sum_ns: 0,
            latency_min_ns: u64::MAX,
            latency_max_ns: 0,
            latency_count: 0,
        }
    }

    fn record_latency(&mut self, elapsed_ns: u64) {
        self.latency_count = self.latency_count.saturating_add(1);
        self.latency_sum_ns = self.latency_sum_ns.saturating_add(elapsed_ns);
        self.latency_min_ns = self.latency_min_ns.min(elapsed_ns);
        self.latency_max_ns = self.latency_max_ns.max(elapsed_ns);
    }

    fn avg_latency_ns(&self) -> u64 {
        if self.latency_count == 0 {
            0
        } else {
            self.latency_sum_ns / self.latency_count
        }
    }

    fn min_latency_ns(&self) -> u64 {
        if self.latency_count == 0 {
            0
        } else {
            self.latency_min_ns
        }
    }

    fn iops(&self) -> u64 {
        rate_per_second(self.ok, self.total_ns)
    }

    fn kib_per_second(&self) -> u64 {
        let bytes = self.ok.saturating_mul(SECTOR_SIZE as u64) as u128;
        if self.total_ns == 0 {
            return 0;
        }
        (bytes * 1_000_000_000 / (self.total_ns as u128 * 1024)) as u64
    }

    pub(super) fn complete(&self) -> bool {
        self.ops == OPS_PER_RUN as u64
            && self.ok == OPS_PER_RUN as u64
            && self.errors == 0
    }
}

fn rate_per_second(count: u64, total_ns: u64) -> u64 {
    if total_ns == 0 {
        return 0;
    }
    ((count as u128) * 1_000_000_000 / total_ns as u128).min(u64::MAX as u128) as u64
}

fn fill_pattern(buffer: &mut [u8; SECTOR_SIZE], lba: u64, seq: u32) {
    for (index, byte) in buffer.iter_mut().enumerate() {
        *byte = (lba as u8)
            ^ (seq as u8).rotate_left(3)
            ^ ((seq >> 8) as u8)
            ^ (index as u8).wrapping_mul(7)
            ^ 0xA5;
    }
}

fn expected_pattern(lba: u64, seq: u32) -> [u8; SECTOR_SIZE] {
    let mut buffer = [0u8; SECTOR_SIZE];
    fill_pattern(&mut buffer, lba, seq);
    buffer
}

fn op_lba(
    base: u64,
    workload: Workload,
    index: usize,
    batch_seq: usize,
    offset: usize,
) -> u64 {
    let slot = if workload.is_random() {
        let perm = offset.wrapping_mul(7).wrapping_add(3) % WORKING_SECTORS;
        let rotation = batch_seq.wrapping_mul(5).wrapping_add(7) % WORKING_SECTORS;
        (perm + rotation) % WORKING_SECTORS
    } else {
        index % WORKING_SECTORS
    };
    base + slot as u64
}

fn prefill_read_region(base: u64) -> Result<(), &'static str> {
    for offset in 0..WORKING_SECTORS {
        let lba = base + offset as u64;
        let mut buffer = expected_pattern(lba, READ_SEED);
        blk::benchmark_write(lba, &mut buffer)?;
    }
    Ok(())
}

fn verify_writes(
    base: u64,
    touched: &[bool; WORKING_SECTORS],
    last_seq: &[u32; WORKING_SECTORS],
) -> Result<(), &'static str> {
    for offset in 0..WORKING_SECTORS {
        if !touched[offset] {
            continue;
        }
        let lba = base + offset as u64;
        if blk::benchmark_read(lba)? != expected_pattern(lba, last_seq[offset]) {
            return Err("write-verify-mismatch");
        }
    }
    Ok(())
}

pub(super) fn warm_up(base: u64) -> Result<(), &'static str> {
    for offset in 0..WARMUP_OPS {
        let lba = base + offset as u64;
        let mut buffer = expected_pattern(lba, 0xFFFF);
        blk::benchmark_write(lba, &mut buffer)?;
        if blk::benchmark_read(lba)? != buffer {
            return Err("warmup-mismatch");
        }
    }
    Ok(())
}

pub(super) fn run_sync(base: u64, workload: Workload) -> Result<RunStats, &'static str> {
    if workload.is_read() || workload.is_mixed() {
        prefill_read_region(base)?;
    }
    let mut stats = RunStats::new();
    let mut touched = [false; WORKING_SECTORS];
    let mut last_seq = [0u32; WORKING_SECTORS];
    let run_start = clock::now_ns();
    for index in 0..OPS_PER_RUN {
        let lba = op_lba(base, workload, index, index, 0);
        let seq = index as u32 + 1;
        let do_write = workload.is_write() || (workload.is_mixed() && index % 2 == 0);
        if do_write {
            let mut buffer = expected_pattern(lba, seq);
            let start = clock::now_ns();
            let result = blk::benchmark_write(lba, &mut buffer);
            stats.record_latency(clock::now_ns().saturating_sub(start));
            stats.ops += 1;
            match result {
                Ok(()) => {
                    stats.ok += 1;
                    let offset = (lba - base) as usize;
                    touched[offset] = true;
                    last_seq[offset] = seq;
                }
                Err(_) => stats.errors += 1,
            }
        } else {
            let offset = (lba - base) as usize;
            let expected_seq = if touched[offset] { last_seq[offset] } else { READ_SEED };
            let start = clock::now_ns();
            let result = blk::benchmark_read(lba);
            stats.record_latency(clock::now_ns().saturating_sub(start));
            stats.ops += 1;
            match result {
                Ok(data) if data == expected_pattern(lba, expected_seq) => stats.ok += 1,
                _ => stats.errors += 1,
            }
        }
    }
    stats.total_ns = clock::now_ns().saturating_sub(run_start);
    if workload.is_write() || workload.is_mixed() {
        if let Err(reason) = verify_writes(base, &touched, &last_seq) {
            crate::kprintln!(
                "[bench] storage_verify_error mode=sync workload={} reason={}",
                workload.name(),
                reason
            );
            stats.errors += 1;
        }
    }
    Ok(stats)
}

pub(super) fn run_async(
    device: &dyn BlockDeviceOps,
    depth: usize,
    base: u64,
    workload: Workload,
) -> Result<RunStats, &'static str> {
    if depth == 0 || depth > MAX_QUEUE_DEPTH {
        return Err("invalid-depth");
    }
    if workload.is_read() || workload.is_mixed() {
        prefill_read_region(base)?;
    }
    let mut queue = BlockQueue::new(depth).map_err(|_| "queue-init-failed")?;
    let mut buffers = [[0u8; SECTOR_SIZE]; MAX_QUEUE_DEPTH];
    let mut slot_lbas = [0u64; MAX_QUEUE_DEPTH];
    let mut slot_seqs = [0u32; MAX_QUEUE_DEPTH];
    let mut slot_ids = [0u64; MAX_QUEUE_DEPTH];
    let mut slot_started_ns = [0u64; MAX_QUEUE_DEPTH];
    let mut slot_write = [false; MAX_QUEUE_DEPTH];
    let mut touched = [false; WORKING_SECTORS];
    let mut last_seq = [0u32; WORKING_SECTORS];
    let mut stats = RunStats::new();
    let run_start = clock::now_ns();
    let mut issued = 0usize;
    let mut batch_seq = 0usize;
    while issued < OPS_PER_RUN {
        let batch = depth.min(OPS_PER_RUN - issued);
        for offset in 0..batch {
            let index = issued + offset;
            let lba = op_lba(base, workload, index, batch_seq, offset);
            let seq = index as u32 + 1;
            slot_lbas[offset] = lba;
            slot_seqs[offset] = seq;
            slot_write[offset] = workload.is_write() || (workload.is_mixed() && index % 2 == 0);
            if slot_write[offset] {
                fill_pattern(&mut buffers[offset], lba, seq);
            }
        }
        let batch_start = clock::now_ns();
        let mut pending = 0usize;
        for offset in 0..batch {
            let op = if slot_write[offset] { BlockOp::Write } else { BlockOp::Read };
            let request = BlockRequest::new(
                allocate_request_id(),
                slot_lbas[offset],
                1,
                op,
                buffers[offset].as_mut_ptr(),
                SECTOR_SIZE as u32,
            )
            .with_timeout_ticks(REQUEST_TIMEOUT_TICKS)
            .with_context(offset);
            slot_ids[offset] = request.id.value();
            slot_started_ns[offset] = clock::now_ns();
            if queue.submit(device, request).is_ok() {
                pending += 1;
            } else {
                stats.ops += 1;
                stats.errors += 1;
            }
        }
        issued += batch;
        batch_seq += 1;
        let mut drained = 0usize;
        while drained < pending {
            if clock::now_ns().saturating_sub(batch_start) > RUN_TIMEOUT_NS {
                if queue.reset(device).is_err() {
                    crate::kprintln!("STORAGE_BENCHMARK_FAIL device-reset-failed");
                    crate::init_failed("storage benchmark device reset failed");
                }
                let remaining = (pending - drained) as u64;
                stats.ops = stats.ops.saturating_add(remaining);
                stats.errors = stats.errors.saturating_add(remaining);
                stats.total_ns = clock::now_ns().saturating_sub(run_start);
                return Ok(stats);
            }
            let Some(completion) = queue.poll_completion(device) else {
                core::hint::spin_loop();
                continue;
            };
            let slot = completion.context;
            let now = clock::now_ns();
            let started = if slot < batch { slot_started_ns[slot] } else { batch_start };
            stats.record_latency(now.saturating_sub(started));
            stats.ops += 1;
            drained += 1;
            if completion.status != BlockStatus::Success
                || slot >= batch
                || completion.id.value() != slot_ids[slot]
            {
                stats.errors += 1;
                continue;
            }
            if slot_write[slot] {
                stats.ok += 1;
                let offset_lba = (slot_lbas[slot] - base) as usize;
                touched[offset_lba] = true;
                last_seq[offset_lba] = slot_seqs[slot];
            } else {
                let lba = slot_lbas[slot];
                let offset_lba = (lba - base) as usize;
                let expected_seq = if touched[offset_lba] { last_seq[offset_lba] } else { READ_SEED };
                if buffers[slot] == expected_pattern(lba, expected_seq) {
                    stats.ok += 1;
                } else {
                    stats.errors += 1;
                }
            }
        }
    }
    stats.total_ns = clock::now_ns().saturating_sub(run_start);
    if workload.is_write() || workload.is_mixed() {
        if let Err(reason) = verify_writes(base, &touched, &last_seq) {
            crate::kprintln!(
                "[bench] storage_verify_error mode=async depth={} workload={} reason={}",
                depth,
                workload.name(),
                reason
            );
            stats.errors += 1;
        }
    }
    Ok(stats)
}

pub(super) fn print_run(mode: &str, depth: usize, workload: Workload, stats: &RunStats) {
    crate::kprintln!(
        "[bench] storage mode={} depth={} workload={} ops={} ok={} errors={} bytes={} total_ns={} avg_latency_ns={} min_latency_ns={} max_latency_ns={} iops={} kib_s={}",
        mode,
        depth,
        workload.name(),
        stats.ops,
        stats.ok,
        stats.errors,
        stats.ok.saturating_mul(SECTOR_SIZE as u64),
        stats.total_ns,
        stats.avg_latency_ns(),
        stats.min_latency_ns(),
        stats.latency_max_ns,
        stats.iops(),
        stats.kib_per_second()
    );
}
