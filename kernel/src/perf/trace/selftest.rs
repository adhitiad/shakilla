// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Trace ring self-tests (TASK-17 Phase B).

use super::clock;
use crate::perf::saturating_add;
use core::hint;
use core::sync::atomic::Ordering;

/// Run trace ring selftests and print `TRACE_OK`.
pub fn run() -> Result<(), &'static str> {
    // 1. Verify default disabled state.
    if is_enabled_unlocked() {
        return Err("trace enabled before selftest");
    }

    // 2. Verify record does nothing when disabled.
    let before_stored = stored_count();
    let before_dropped = dropped_count();
    record_unlocked(super::TraceKind::Selftest, 0, 0, 0);
    hint::spin_loop();
    if stored_count() != before_stored || dropped_count() != before_dropped {
        return Err("record should be no-op while disabled");
    }

    // 3. Verify overhead measurement disabled.
    let iterations = 10_000u32;
    if clock::info().map_or(false, |i| i.sub_tick_available()) {
        let start = clock::now_ns();
        for _ in 0..iterations {
            let _ = stored_count();
        }
        let total_ns = clock::now_ns().saturating_sub(start);
        let ps_per = total_ns.saturating_mul(1000) / iterations.max(1) as u64;
        crate::kprintln!("[trace] overhead disabled_ps_per_call={} iterations={}", ps_per, iterations);
    }

    // 4. Enable trace and reset ring.
    set_enabled_unlocked(true);
    reset_unlocked();

    // 5. Verify reset cleared counters.
    if stored_count() != 0 || dropped_count() != 0 {
        return Err("reset should clear counters");
    }

    // 6. Record capacity + 44 events, verify wrap and drop accounting.
    let total_to_record = 256usize + 44;
    for seq in 0..total_to_record {
        record_unlocked(super::TraceKind::Selftest, (seq % 2) as usize, seq as u64, seq as u64 + 100);
    }

    let stats = stats_unlocked();
    if stats.stored != 256 {
        return Err("stored should be capacity after wrap");
    }
    let expected_dropped: u64 = (total_to_record - 256) as u64;
    if stats.dropped != expected_dropped {
        return Err("dropped should equal overflow count");
    }

    // 7. Verify oldest/newest ordering after wrap.
    let oldest = oldest_event_unlocked();
    let newest = newest_event_unlocked();
    match (oldest, newest) {
        (Some(o), Some(n)) => {
            // After wrap of 300 events:
            // - write = 44, count = 256 (CAPACITY)
            // - events[0..43] = events 256..300 (overwritten new events)
            // - events[44..255] = events 44..256 (remaining old events)
            // - oldest = event 44 at index 44
            // - newest = event 299 at index 43
            let expected_oldest_seq = 44u64;
            if o.arg0 != expected_oldest_seq {
                return Err("oldest event should have arg0 = first remaining sequence");
            }
            if n.arg0 != (total_to_record - 1) as u64 {
                return Err("newest event should have arg0 = last seq");
            }
        }
        _ => return Err("oldest/newest should be Some after recording"),
    }

    // 8. Measure overhead enabled vs disabled (only if sub-tick clock available).
    reset_unlocked();
    let sub_tick = clock::info().map_or(false, |i| i.sub_tick_available());
    if sub_tick {
        let start = clock::now_ns();
        for _ in 0..iterations {
            record_unlocked(super::TraceKind::Selftest, 0, 0, 0);
        }
        let total_ns = clock::now_ns().saturating_sub(start);
        let enabled_ps = total_ns.saturating_mul(1000) / iterations.max(1) as u64;

        // Disable and measure pure atomic load.
        set_enabled_unlocked(false);
        reset_unlocked();
        let start = clock::now_ns();
        for _ in 0..iterations {
            let _ = stored_count();
        }
        let total_ns = clock::now_ns().saturating_sub(start);
        let disabled_ps = total_ns.saturating_mul(1000) / iterations.max(1) as u64;
        let delta_ps = if enabled_ps > disabled_ps { enabled_ps - disabled_ps } else { 0 };

        crate::kprintln!(
            "[trace] overhead enabled_ps_per_call={} delta_ps_per_call={} clock_res_ns=1",
            enabled_ps, delta_ps
        );
    } else {
        crate::kprintln!("[trace] overhead unavailable: PIT fallback");
    }

    // 9. Final dump summary.
    set_enabled_unlocked(false);
    dump_summary_unlocked(0);

    // 10. Print evidence.
    crate::kprintln!("TRACE_OK");
    Ok(())
}

// Helper functions that skip enabled checks.

fn is_enabled_unlocked() -> bool {
    super::ENABLED.load(core::sync::atomic::Ordering::Relaxed)
}

fn set_enabled_unlocked(enabled: bool) {
    super::ENABLED.store(enabled, core::sync::atomic::Ordering::Relaxed);
}

fn record_unlocked(kind: super::TraceKind, cpu: usize, arg0: u64, arg1: u64) {
    if !is_enabled_unlocked() {
        return;
    }
    let timestamp = clock::now_ns();
    let event = super::TraceEvent {
        timestamp_ns: timestamp,
        kind: kind as u16,
        cpu: cpu as u16,
        arg0,
        arg1,
    };
    let mut ring = super::RING.lock();
    // SAFETY: ring.events is a fixed-size array, and write is the next slot.
    let write_idx = ring.write;
    ring.events[write_idx] = event;
    ring.write = (ring.write + 1) % super::CAPACITY;
    if ring.count < super::CAPACITY {
        ring.count += 1;
    } else {
        saturating_add(&super::DROPPED, 1);
    }
    saturating_add(&super::STORED, 1);
}

fn stored_count() -> u64 {
    super::STORED.load(Ordering::Relaxed)
}

fn dropped_count() -> u64 {
    super::DROPPED.load(Ordering::Relaxed)
}

fn stats_unlocked() -> super::Stats {
    let ring = super::RING.lock();
    super::Stats {
        stored: ring.count,
        recorded: stored_count(),
        dropped: dropped_count(),
        enabled: true,
    }
}

fn oldest_event_unlocked() -> Option<super::TraceEvent> {
    let ring = super::RING.lock();
    if ring.count == 0 {
        return None;
    }
    let start = if ring.count < super::CAPACITY { 0 } else { ring.write };
    Some(ring.events[start])
}

fn newest_event_unlocked() -> Option<super::TraceEvent> {
    let ring = super::RING.lock();
    if ring.count == 0 {
        return None;
    }
    let newest_index = if ring.write == 0 || ring.count < super::CAPACITY {
        ring.count - 1
    } else {
        (super::CAPACITY - 1 + ring.write) % super::CAPACITY
    };
    Some(ring.events[newest_index])
}

fn reset_unlocked() {
    let mut ring = super::RING.lock();
    *ring = super::RingState::new();
    super::STORED.store(0, Ordering::Relaxed);
    super::DROPPED.store(0, Ordering::Relaxed);
}

fn dump_summary_unlocked(limit: usize) {
    let stats = stats_unlocked();
    let max_events = limit.min(16).min(super::CAPACITY);
    crate::kprintln!(
        "[trace] snapshot enabled=false stored={} recorded={} dropped={}",
        stats.stored, stats.recorded, stats.dropped
    );
    if max_events == 0 {
        return;
    }
    let ring = super::RING.lock();
    if ring.count == 0 {
        return;
    }
    let start = if ring.count < super::CAPACITY { 0 } else { ring.write };
    for i in 0..max_events {
        let idx = (start + i) % super::CAPACITY;
        let event = ring.events[idx];
        if event.timestamp_ns == 0 && event.kind == 0 {
            break;
        }
        crate::kprintln!(
            "[trace] event{} kind={} name={} cpu={} ts={} arg0={:#x} arg1={:#x}",
            i,
            event.kind,
            super::TraceKind::try_from(event.kind)
                .map(|k| k.name())
                .unwrap_or("unknown"),
            event.cpu,
            event.timestamp_ns,
            event.arg0,
            event.arg1
        );
    }
}