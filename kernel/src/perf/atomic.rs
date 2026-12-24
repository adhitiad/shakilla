// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Saturating atomic counter helpers used by TASK-17 telemetry and tracing.
//!
//! Counters saturate at `u64::MAX` instead of wrapping backwards, matching the
//! counter contract in `docs/internal/subsystems/performance.md`. A saturated
//! value is reported as `saturated=true` alongside `u64::MAX`.

use core::sync::atomic::{AtomicU64, Ordering};

/// Add `value` to `counter`, clamping at `u64::MAX`; returns the new value.
pub(crate) fn saturating_add(counter: &AtomicU64, value: u64) -> u64 {
    if value == 0 {
        return counter.load(Ordering::Relaxed);
    }
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let next = current.saturating_add(value);
        if next == current {
            return current;
        }
        match counter.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(actual) => current = actual,
        }
    }
}

/// Increment `counter` by one, saturating at `u64::MAX`.
pub(crate) fn saturating_inc(counter: &AtomicU64) -> u64 {
    saturating_add(counter, 1)
}
