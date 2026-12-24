// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Per-CPU telemetry storage for counters not already owned by another task.
//!
//! Each logical CPU owns one cache-line-separated block and is the only writer
//! of its fields. Scheduler counters stay in `sched::SchedulerStats`; frame and
//! heap counters stay in `memory::frame`/`memory::heap` and are read through
//! their existing snapshots rather than duplicated here.

use crate::arch::MAX_CPUS;
use core::sync::atomic::{AtomicU64, Ordering};

/// Per-CPU counters written only by the owning CPU.
#[repr(align(64))]
pub(super) struct CpuCounters {
    pub(super) page_faults: AtomicU64,
    pub(super) demand_zero_faults: AtomicU64,
}

impl CpuCounters {
    const fn new() -> Self {
        Self {
            page_faults: AtomicU64::new(0),
            demand_zero_faults: AtomicU64::new(0),
        }
    }
}

static CPU_COUNTERS: [CpuCounters; MAX_CPUS] = [const { CpuCounters::new() }; MAX_CPUS];

/// Increment the calling CPU's page-fault counters.
pub(super) fn add_page_fault(cpu: usize, demand_zero: bool) {
    if cpu >= MAX_CPUS {
        return;
    }
    let counters = &CPU_COUNTERS[cpu];
    crate::perf::saturating_inc(&counters.page_faults);
    if demand_zero {
        crate::perf::saturating_inc(&counters.demand_zero_faults);
    }
}

/// Read the owning CPU's page-fault counters without modifying them.
pub(super) fn read_page_faults(cpu: usize) -> Option<(u64, u64)> {
    if cpu >= MAX_CPUS {
        return None;
    }
    let counters = &CPU_COUNTERS[cpu];
    Some((
        counters.page_faults.load(Ordering::Relaxed),
        counters.demand_zero_faults.load(Ordering::Relaxed),
    ))
}

/// Explicitly reset one CPU's page-fault counters and return the old values.
///
/// Callers must ensure the target CPU is quiescent or accept that a concurrent
/// increment racing with the exchange is lost; the self-test uses it only while
/// the target CPU is idle.
pub(super) fn reset_page_faults(cpu: usize) -> Option<(u64, u64)> {
    if cpu >= MAX_CPUS {
        return None;
    }
    let counters = &CPU_COUNTERS[cpu];
    let faults = counters.page_faults.swap(0, Ordering::Relaxed);
    let demand_zero = counters.demand_zero_faults.swap(0, Ordering::Relaxed);
    Some((faults, demand_zero))
}
