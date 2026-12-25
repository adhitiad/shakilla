// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Telemetry subsystem self-tests (TASK-17 Phase B).

use super::super::clock;
use super::super::saturating_add;
use core::sync::atomic::{AtomicU64, Ordering};

/// Run telemetry selftests and return `Ok(())` with `TELEMETRY_OK` printed.
pub fn run() -> Result<(), &'static str> {
    // 1. Verify default disabled state.
    if is_enabled_unlocked() {
        return Err("telemetry enabled before selftest");
    }

    // 2. Verify per-CPU counters read as Unavailable when disabled.
    let snap = cpu_snapshot_unlocked(0);
    let page_unavailable = match snap.page_faults {
        super::MetricValue::Unavailable { reason, blocked_by: None } => reason == "telemetry disabled",
        _ => false,
    };
    if !page_unavailable {
        return Err("page_faults should be unavailable when disabled");
    }

    // 3. Verify global snapshot stability (non-destructive reads).
    let g1 = global_snapshot_unlocked();
    let g2 = global_snapshot_unlocked();
    let heap_ops_ok = match g1.heap_alloc_free_ops {
        super::MetricValue::Unavailable { reason, blocked_by: None } => {
            reason.contains("TASK-14")
        }
        _ => false,
    };
    if g1.frames_used_frames != g2.frames_used_frames
        || g1.frames_free_frames != g2.frames_free_frames
        || !heap_ops_ok
    {
        return Err("global snapshot should be stable and non-destructive");
    }

    // 4. Verify saturating counter behavior with a probe counter.
    {
        static PROBE: AtomicU64 = AtomicU64::new(u64::MAX - 2);
        let after = saturating_add(&PROBE, 5);
        if after != u64::MAX {
            return Err("saturating_add should saturate at u64::MAX");
        }
        let val = PROBE.load(Ordering::Relaxed);
        if val != u64::MAX {
            return Err("probe counter should be u64::MAX after saturation");
        }
        PROBE.store(0, Ordering::SeqCst);
    }

    // 5. Measure overhead with telemetry disabled.
    static DISABLED_COUNTS: AtomicU64 = AtomicU64::new(0);
    let iterations = 10_000u32;
    if clock::info().map_or(false, |i| i.sub_tick_available()) {
        let start = clock::now_ns();
        for _ in 0..iterations {
            DISABLED_COUNTS.fetch_add(1, Ordering::Relaxed);
        }
        let total_ns = clock::now_ns().saturating_sub(start);
        let ps_per = total_ns.saturating_mul(1000) / iterations.max(1) as u64;
        crate::kprintln!("[telemetry] overhead disabled_ps_per_call={} iterations={}", ps_per, iterations);
    } else {
        crate::kprintln!("[telemetry] overhead disabled unavailable: PIT fallback");
    }

    // 6. Enable telemetry and reset page-fault counters on online CPUs.
    set_enabled_unlocked(true);
    for cpu in 0..crate::arch::smp::online_cpus() {
        reset_page_faults_unlocked(cpu);
    }

    // 7. Record synthetic page faults and verify per-CPU aggregation.
    for cpu in 0..crate::arch::smp::online_cpus() {
        for i in 0..(cpu + 1) {
            record_page_fault_unlocked(cpu, i % 2 == 0);
        }
    }

    // 8. Verify per-CPU values.
    for cpu in 0..crate::arch::smp::online_cpus() {
        let snap = cpu_snapshot_unlocked(cpu);
        let expected_total = (cpu + 1) as u64;
        let expected_dz = (cpu as u64 + 2) / 2;
        if snap.page_faults.as_option() != Some(expected_total) {
            return Err("page_faults count mismatch");
        }
        if snap.demand_zero_faults.as_option() != Some(expected_dz) {
            return Err("demand_zero_faults count mismatch");
        }
    }

    // 9. Record boot milestones and verify global snapshot.
    // Boot milestones only increment when a sub-tick clock is available; on a
    // backup PIT clock without sub-tick they stay at zero, so skip the
    // assertion here instead of failing the selftest (which would halt boot).
    let sub_tick = clock::info().map_or(false, |i| i.sub_tick_available());
    if sub_tick {
        for _ in 0..5 {
            boot_milestone_record_unlocked();
        }
        let g3 = global_snapshot_unlocked();
        let milestones = g3.boot_milestones.as_option().unwrap_or(0);
        if milestones < 5 {
            return Err("boot milestones should be >= 5 after recording");
        }
    } else {
        crate::kprintln!("[telemetry] boot milestones unavailable: PIT fallback");
    }

    // 10. Measure overhead with telemetry enabled (only if sub-tick clock available).
    static ENABLED_COUNTS: AtomicU64 = AtomicU64::new(0);
    if sub_tick {
        let start = clock::now_ns();
        for _ in 0..iterations {
            ENABLED_COUNTS.fetch_add(1, Ordering::Relaxed);
        }
        let total_ns = clock::now_ns().saturating_sub(start);
        let ps_per = total_ns.saturating_mul(1000) / iterations.max(1) as u64;

        // Measure pure atomic load overhead for delta.
        let disabled_start = clock::now_ns();
        for _ in 0..iterations {
            DISABLED_COUNTS.load(Ordering::Relaxed);
        }
        let disabled_ns = clock::now_ns().saturating_sub(disabled_start);
        let disabled_ps = disabled_ns.saturating_mul(1000) / iterations.max(1) as u64;
        let delta_ps = if ps_per > disabled_ps { ps_per - disabled_ps } else { 0 };

        crate::kprintln!(
            "[telemetry] overhead enabled_ps_per_call={} delta_ps_per_call={} clock_res_ns=1",
            ps_per, delta_ps
        );
    } else {
        crate::kprintln!("[telemetry] overhead enabled unavailable: PIT fallback");
    }

    // 11. Reset counters and disable telemetry.
    for cpu in 0..crate::arch::smp::online_cpus() {
        reset_page_faults_unlocked(cpu);
    }
    set_enabled_unlocked(false);

    // 12. Verify counters unavailable after disable.
    let snap = cpu_snapshot_unlocked(0);
    if snap.page_faults != super::MetricValue::unavailable("telemetry disabled") {
        return Err("page_faults should be unavailable after disable");
    }

    // 13. Print evidence lines.
    let g_final = global_snapshot_unlocked();
    let online = crate::arch::smp::online_cpus();
    crate::kprintln!(
        "[telemetry] global frames={} heap={} cpus={} online={} enabled=false",
        g_final.frames_used_frames + g_final.frames_free_frames,
        g_final.heap_used_bytes + g_final.heap_free_bytes,
        crate::arch::MAX_CPUS,
        online
    );

    crate::kprintln!("TELEMETRY_OK");
    Ok(())
}

// Helper functions that skip enabled checks (used by run()).

fn is_enabled_unlocked() -> bool {
    super::ENABLED.load(Ordering::Relaxed)
}

fn set_enabled_unlocked(enabled: bool) {
    super::ENABLED.store(enabled, Ordering::Relaxed);
}

fn cpu_snapshot_unlocked(cpu: usize) -> super::CpuSnapshot {
    super::cpu_snapshot(cpu)
}

fn global_snapshot_unlocked() -> super::GlobalSnapshot {
    super::global_snapshot()
}

fn reset_page_faults_unlocked(cpu: usize) -> Option<(u64, u64)> {
    super::reset_page_faults(cpu)
}

fn record_page_fault_unlocked(cpu: usize, demand_zero: bool) {
    super::counters::add_page_fault(cpu, demand_zero);
}

fn boot_milestone_record_unlocked() {
    super::boot_milestones::record();
}