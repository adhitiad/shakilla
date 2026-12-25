// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Per-CPU telemetry counters and global snapshot APIs (TASK-17 Phase B).
//!
//! Counters are disabled by default and can be enabled at runtime by the kernel.
//! The tracing ring is a separate module with its own enable flag.
//!
//! ## Counter semantics
//!
//! - **Ownership**: Per-CPU counters (page faults) are written only by the owning CPU.
//! - **Read**: Non-destructive; reading never resets a counter.
//!   - `cpu_snapshot(cpu)` returns `Unavailable` for any CPU not online.
//!   - `global_snapshot()` is always available and reads existing scheduler/frame/heap stats.
//! - **Reset**: `reset_page_faults(cpu)` swaps to 0; the caller must ensure quiescence.
//! - **Overflow**: Counters use saturating add and report saturation via `saturated` field in values.

pub mod counters;
pub mod selftest;

use core::sync::atomic::{AtomicBool, Ordering};

pub(crate) static ENABLED: AtomicBool = AtomicBool::new(false);

/// Check whether telemetry is currently enabled.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Value with explicit OK/Unavailable status for metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricValue {
    /// A measured value, possibly saturated.
    Ok { value: u64, saturated: bool },
    /// Unavailable for the given reason, optionally with a blocking task reference.
    Unavailable { reason: &'static str, blocked_by: Option<&'static str> },
}

impl MetricValue {
    /// Create an OK value with automatic saturation detection.
    #[allow(dead_code)] // API for future use.
    pub fn ok(value: u64) -> Self {
        Self::Ok {
            value,
            saturated: value == u64::MAX,
        }
    }

    /// Create an unavailable envelope.
    pub const fn unavailable(reason: &'static str) -> Self {
        Self::Unavailable { reason, blocked_by: None }
    }

    /// Create an unavailable envelope with a blocking task reference.
    #[allow(dead_code)] // API for future use.
    pub const fn unavailable_blocked(reason: &'static str, blocked_by: &'static str) -> Self {
        Self::Unavailable {
            reason,
            blocked_by: Some(blocked_by),
        }
    }

    /// Returns `Some(v)` if OK, or `None` if unavailable.
    pub fn as_option(&self) -> Option<u64> {
        match self {
            MetricValue::Ok { value, .. } => Some(*value),
            MetricValue::Unavailable { .. } => None,
        }
    }
}

/// Per-CPU snapshot of telemetry values.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // Fields used in Debug derive expansion.
pub struct CpuSnapshot {
    /// Logical CPU index.
    pub cpu: u8,
    /// Total page faults on this CPU.
    pub page_faults: MetricValue,
    /// Demand-zero faults on this CPU.
    pub demand_zero_faults: MetricValue,
    /// Scheduler dispatch count (from existing TASK-13 counter).
    pub dispatches: u64,
    /// Scheduler preemption count (from existing TASK-13 counter).
    pub preemptions: u64,
    /// Scheduler context switches (new counter).
    pub context_switches: u64,
}

/// Snapshot of global metrics.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // Fields used in Debug derive expansion.
pub struct GlobalSnapshot {
    /// Total allocated frames (from TASK-14 frame::stats).
    pub frames_used_frames: u64,
    /// Total free frames (from TASK-14 frame::stats).
    pub frames_free_frames: u64,
    /// Total RAM size in bytes (frames * 4KB).
    pub ram_total_bytes: u64,
    /// Number of usable RAM banks.
    pub ram_bank_count: u64,
    /// Heap used bytes (from TASK-14 heap::stats).
    pub heap_used_bytes: u64,
    /// Heap free bytes (from TASK-14 heap::stats).
    pub heap_free_bytes: u64,
    /// Cumulative heap allocation operations (not exposed by TASK-14, unavailable).
    pub heap_alloc_free_ops: MetricValue,
    /// Logical CPUs online (from TASK-16/TASK-13).
    pub cpu_online_count: u32,
    /// CPU topology (from TASK-16), unavailable until BSP reports.
    pub cpu_topology: MetricValue,
    /// VRAM per GPU in bytes (from TASK-19, not started).
    pub vram_bytes: MetricValue,
    /// Storage device count and models (from TASK-15, not finished).
    pub storage_devices: MetricValue,
    /// Selected boot device (from TASK-15 bootloader, not finished).
    pub boot_device: MetricValue,
    /// Number of observed boot milestones (when enabled).
    pub boot_milestones: MetricValue,
    /// Whether telemetry is currently enabled.
    pub enabled: bool,
}

/// Return the per-CPU telemetry snapshot for the given logical CPU.
///
/// Returns `Unavailable` for page fault counters if the CPU is not online
/// or if telemetry is disabled. Scheduler counters are always readable.
pub fn cpu_snapshot(cpu: usize) -> CpuSnapshot {
    let online = crate::arch::smp::online_cpus();
    let cpu_u8 = if cpu < u8::MAX as usize { cpu as u8 } else { u8::MAX };

    let (page_faults, demand_zero) = counters::read_page_faults(cpu)
        .map(|(pf, dz)| {
            let pf_val = MetricValue::ok(pf);
            let dz_val = MetricValue::ok(dz);
            (pf_val, dz_val)
        })
        .unwrap_or_else(|| {
            let reason = if cpu >= online { "cpu not online" } else { "cpu index out of bounds" };
            (MetricValue::unavailable(reason), MetricValue::unavailable(reason))
        });

    let stats = if cpu < crate::arch::MAX_CPUS {
        crate::sched::stats(cpu)
    } else {
        static ZERO: crate::sched::SchedulerStats = crate::sched::SchedulerStats::new();
        &ZERO
    };

    let disabled_state = MetricValue::unavailable("telemetry disabled");
    CpuSnapshot {
        cpu: cpu_u8,
        page_faults: if is_enabled() { page_faults } else { disabled_state },
        demand_zero_faults: if is_enabled() { demand_zero } else { disabled_state },
        dispatches: stats.dispatches.load(Ordering::Relaxed),
        preemptions: stats.preemptions.load(Ordering::Relaxed),
        context_switches: stats.context_switches.load(Ordering::Relaxed),
    }
}

/// Return a non-destructive snapshot of global telemetry metrics.
///
/// Scheduler, frame, and heap counters are always available; they are read from
/// the existing TASK-13/TASK-14 storage without modification.
pub fn global_snapshot() -> GlobalSnapshot {
    let frames = crate::memory::frame::stats();
    let heap = crate::memory::heap::stats();

    // CPU topology from TASK-16, always available after BSP probe.
    let cpu_topology = crate::arch::cpu::topology()
        .map(|t| MetricValue::ok((t.logical as u64).max(1)))
        .unwrap_or_else(|| MetricValue::unavailable("CPU topology not yet probed"));

    // RAM size in bytes (4KB per frame).
    let ram_total_bytes = (frames.total_frames as u64) * 4096;

    GlobalSnapshot {
        frames_used_frames: frames.used_frames as u64,
        frames_free_frames: frames.free_frames as u64,
        ram_total_bytes,
        ram_bank_count: frames.usable_banks as u64,
        heap_used_bytes: heap.used_bytes as u64,
        heap_free_bytes: heap.free_bytes as u64,
        heap_alloc_free_ops: MetricValue::unavailable("TASK-14 heap snapshot exposes bytes only"),
        cpu_online_count: crate::arch::smp::online_cpus() as u32,
        cpu_topology,
        vram_bytes: MetricValue::unavailable("TASK-19 VRAM not implemented"),
        storage_devices: MetricValue::unavailable("TASK-15 storage registry not available"),
        boot_device: MetricValue::unavailable("TASK-15 bootloader/boot-device selection not available"),
        boot_milestones: if is_enabled() {
            MetricValue::ok(boot_milestones::read())
        } else {
            MetricValue::unavailable("telemetry disabled")
        },
        enabled: is_enabled(),
    }
}

/// Reset page-fault counters for a quiescent CPU. Returns old values.
pub fn reset_page_faults(cpu: usize) -> Option<(u64, u64)> {
    if !is_enabled() {
        return None;
    }
    counters::reset_page_faults(cpu)
}

/// Increment page-fault telemetry for the current CPU.
///
/// Call from the page-fault handler when the fault was for demand-zero.
/// When telemetry is disabled, this is a no-op. Records both the counter
/// and a trace event (kind=PageFault, arg0=address, arg1=1 for demand-zero).
pub fn record_page_fault(demand_zero: bool, address: u64) {
    if !is_enabled() {
        return;
    }
    let cpu = crate::arch::apic::current_cpu();
    counters::add_page_fault(cpu, demand_zero);
    // Record trace event for page fault (when trace is enabled separately).
    if super::trace::is_enabled() {
        super::trace::record(
            super::trace::TraceKind::PageFault,
            cpu,
            address,
            if demand_zero { 1 } else { 0 },
        );
    }
}

mod boot_milestones {
    use super::super::clock;
    use core::sync::atomic::AtomicU64;

    static COUNT: AtomicU64 = AtomicU64::new(0);

    pub fn record() {
        if !super::is_enabled() {
            return;
        }
        if clock::info().map_or(false, |i| i.sub_tick_available()) {
            super::super::saturating_add(&COUNT, 1);
        }
    }

    pub fn read() -> u64 {
        COUNT.load(core::sync::atomic::Ordering::Relaxed)
    }
}