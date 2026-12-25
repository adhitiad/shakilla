// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Scheduler watchdog for lockup detection.

use core::sync::atomic::{AtomicU64, Ordering};

/// Last tick count observed by the watchdog.
static LAST_TICK: AtomicU64 = AtomicU64::new(0);

/// Threshold for missed ticks before declaring a lockup (~1 second at 100 Hz).
const MISSED_TICK_THRESHOLD: u64 = 100;

/// Record the scheduler watchdog state on timer tick.
/// Should be called from the timer preemption callback in interrupt_dispatch.
pub fn record_tick() {
    let current = super::ticks();
    LAST_TICK.store(current, Ordering::Relaxed);
}

/// Check scheduler health: returns Some((ticks_elapsed, missed_count)) or None if OK.
/// Use for debugging and lockup detection.
#[allow(dead_code)]
pub fn status() -> Option<(u64, u64)> {
    let current = super::ticks();
    let last = LAST_TICK.load(Ordering::Relaxed);
    if current == 0 || last == 0 {
        return None;
    }
    let elapsed = current.saturating_sub(last);
    let missed = if current > last { elapsed } else { 0 };
    Some((elapsed, missed))
}

/// Check for lockup: returns true if scheduler appears stuck.
#[allow(dead_code)]
pub fn is_lockup() -> bool {
    let current = super::ticks();
    let last = LAST_TICK.load(Ordering::Relaxed);
    current > 0 && last > 0 && (current - last) > MISSED_TICK_THRESHOLD
}

/// Get the last recorded tick count for diagnostics.
#[allow(dead_code)]
pub fn last_tick() -> u64 {
    LAST_TICK.load(Ordering::Relaxed)
}