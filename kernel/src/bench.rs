// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Minimal TSC-based microbenchmark harness.
//!
//! This is the TASK-16 Phase C baseline, deliberately kept small so TASK-17
//! (performance telemetry and benchmark framework) can absorb it instead of
//! competing with it:
//!
//! - here: ordered timestamp reads, warm-up, repeated samples and a
//!   min/median/mean/max summary for in-kernel microbenchmarks;
//! - TASK-17: timer contract and calibration, metric schema, machine-readable
//!   output, environment/build metadata, per-CPU counters, tracing, regression
//!   bands and CI integration.
//!
//! Cycles are only comparable within one run on one machine: the TSC is not
//! calibrated against wall time yet, and QEMU's TSC frequency depends on the
//! host. Context-switch and syscall round-trip latency are not measured here:
//! the PIT-backed clock has 10 ms resolution, so sub-millisecond numbers would
//! be fabricated until TASK-17 provides a high-resolution monotonic source.

const SAMPLES: usize = 15;
const WARMUP: usize = 3;
const BUFFER_BYTES: usize = 16 * 1024;

/// Summary of one benchmark's samples, in TSC cycles.
#[derive(Clone, Copy)]
pub struct Stats {
    pub n: usize,
    pub min: u64,
    pub median: u64,
    pub mean: u64,
    pub max: u64,
}

/// Aligned scratch buffer for memory and FPU benchmarks.
#[repr(C, align(64))]
struct Buffer([u8; BUFFER_BYTES]);

/// 512-byte FXSAVE area (16-byte aligned as FXSAVE requires).
#[repr(C, align(16))]
struct FxArea([u8; 512]);

/// Run `op` after warm-up and summarize `SAMPLES` timed iterations.
pub fn measure(mut op: impl FnMut()) -> Stats {
    for _ in 0..WARMUP {
        op();
    }
    let mut values = [0u64; SAMPLES];
    for slot in values.iter_mut() {
        let start = crate::arch::rdtsc_ordered();
        op();
        *slot = crate::arch::rdtsc_ordered().saturating_sub(start);
    }
    stats_from(&mut values)
}

fn sort(values: &mut [u64; SAMPLES]) {
    for index in 1..SAMPLES {
        let mut position = index;
        while position > 0 && values[position - 1] > values[position] {
            values.swap(position - 1, position);
            position -= 1;
        }
    }
}

fn stats_from(values: &mut [u64; SAMPLES]) -> Stats {
    sort(values);
    let mut sum = 0u64;
    for &value in values.iter() {
        sum += value;
    }
    Stats {
        n: SAMPLES,
        min: values[0],
        median: values[SAMPLES / 2],
        mean: sum / SAMPLES as u64,
        max: values[SAMPLES - 1],
    }
}

pub fn report(name: &str, stats: Stats) {
    crate::kprintln!(
        "[bench] {}: min={} median={} mean={} max={} n={} cyc",
        name,
        stats.min,
        stats.median,
        stats.mean,
        stats.max,
        stats.n
    );
}

/// Deterministic check of the statistics math (no timing involved). The
/// input 15..1 has median and mean 8.
fn selftest() -> bool {
    let mut values = [0u64; SAMPLES];
    for (index, slot) in values.iter_mut().enumerate() {
        *slot = (SAMPLES - index) as u64;
    }
    let stats = stats_from(&mut values);
    SAMPLES == 15 && stats.min == 1 && stats.max == 15 && stats.median == 8 && stats.mean == 8
}

/// Run the Phase C baselines. Called once from `kernel_main` before SMP start
/// so the numbers are single-CPU and deterministic.
pub fn run() {
    if selftest() {
        crate::kprintln!("BENCH_SELFTEST_OK");
    } else {
        crate::kprintln!("[bench] statistics self-test failed");
    }
    fpu_context();
    memory_routines();
    spinlock();
}

/// Cost of one x87/SSE context save and one restore, the per-switch work of
/// the FPU path (`sched::save_current` / `load_thread`).
fn fpu_context() {
    let mut area = FxArea([0u8; 512]);
    // SAFETY: `area` is 512 writable bytes, 16-byte aligned, and CR0.EM/TS
    // are clear after boot.
    unsafe { crate::arch::fpu::fxsave(area.0.as_mut_ptr()) };
    // SAFETY: same area, now holding a valid FXSAVE image.
    let save = measure(|| unsafe { crate::arch::fpu::fxsave(area.0.as_mut_ptr()) });
    report("fxsave (512 B)", save);
    // SAFETY: `area` holds the image written above; restoring it leaves the
    // live state unchanged.
    let restore = measure(|| unsafe { crate::arch::fpu::fxrstor(area.0.as_ptr()) });
    report("fxrstor (512 B)", restore);
}

/// Scalar memory zero/copy baselines. The compiler lowers these to the
/// platform's mem routines; Phase D can add explicit SIMD variants and
/// compare them against these numbers.
fn memory_routines() {
    let mut target = Buffer([0xAA; BUFFER_BYTES]);
    let zero = measure(|| {
        let pointer = core::hint::black_box(target.0.as_mut_ptr());
        // SAFETY: `pointer` covers `BUFFER_BYTES` writable bytes.
        unsafe { core::ptr::write_bytes(pointer, 0, BUFFER_BYTES) };
    });
    report("memset 16 KiB", zero);

    let mut source = Buffer([0; BUFFER_BYTES]);
    source.0.fill(0x5A);
    let copy = measure(|| {
        let from = core::hint::black_box(source.0.as_ptr());
        let to = core::hint::black_box(target.0.as_mut_ptr());
        // SAFETY: source and target are distinct 16 KiB buffers.
        unsafe { core::ptr::copy_nonoverlapping(from, to, BUFFER_BYTES) };
    });
    report("memcpy 16 KiB", copy);
}

/// Uncontended acquire/release cost: the lock baseline Phase E contends.
fn spinlock() {
    static COUNTER: spin::Mutex<u64> = spin::Mutex::new(0);
    let stats = measure(|| {
        let mut guard = COUNTER.lock();
        *guard = guard.wrapping_add(1);
    });
    report("spinlock acquire+release", stats);
}
