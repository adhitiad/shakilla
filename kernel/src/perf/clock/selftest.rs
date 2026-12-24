// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Clock self-tests: monotonicity, PIT coherence, forced PIT fallback and the
//! `[clock]` serial metadata lines.

use super::calibration::measure_interval;
use super::{ClockError, ClockInfo, ClockSource, Config, PIT_TICK_NS};

const MONOTONIC_READS: usize = 64;
/// Primary coherence window: eight PIT ticks (80 ms nominal).
const COHERENCE_TICKS: u64 = 8;
/// Fallback coherence window: one PIT tick (10 ms nominal).
const FALLBACK_COHERENCE_TICKS: u64 = 1;
/// Primary coherence tolerance: 5% of the nominal tick interval.
const COHERENCE_TOLERANCE_DIVISOR: u64 = 20;

/// Read the candidate clock repeatedly and require non-decreasing values.
pub(super) fn monotonic(config: &Config) -> bool {
    let mut previous = config.now_ns();
    for _ in 0..MONOTONIC_READS {
        let now = config.now_ns();
        if now < previous {
            return false;
        }
        previous = now;
    }
    true
}

/// Compare the candidate clock against observed PIT ticks.
pub(super) fn coherence(config: &Config) -> Result<u64, ClockError> {
    let (measured_ns, elapsed_ticks) = measure_interval(config, COHERENCE_TICKS);
    if measured_ns == 0 || elapsed_ticks == 0 {
        return Err(ClockError::Coherence);
    }
    // The nominal 10 ms tick is the common reference; the ~69 ppm difference
    // between it and the exact PIT divisor ratio is far inside the tolerance.
    let expected_ns = elapsed_ticks.saturating_mul(PIT_TICK_NS);
    let difference = measured_ns.abs_diff(expected_ns);
    if difference > expected_ns / COHERENCE_TOLERANCE_DIVISOR {
        return Err(ClockError::Coherence);
    }
    let residual_ppm = ((difference as u128) * 1_000_000u128 / (expected_ns as u128).max(1)) as u64;
    Ok(residual_ppm)
}

/// Validate the forced PIT backend: exact tick steps, no sub-tick capability,
/// plus monotonicity and PIT coherence. Returns the measured residual (0 ppm).
pub(super) fn fallback(config: &Config) -> Result<u64, ClockError> {
    let info = config.info();
    if info.source != ClockSource::Pit
        || !info.fallback
        || info.resolution_ns != PIT_TICK_NS
        || info.accuracy_ppm.is_some()
        || info.invariant_tsc.is_some()
        || info.frequency_hz.is_some()
        || info.calibration_ticks.is_some()
        || info.sub_tick_available()
    {
        return Err(ClockError::FallbackMetadata);
    }
    if !monotonic(config) {
        return Err(ClockError::FallbackMonotonicity);
    }
    let (measured_ns, elapsed_ticks) = measure_interval(config, FALLBACK_COHERENCE_TICKS);
    if elapsed_ticks == 0 || measured_ns != elapsed_ticks.saturating_mul(PIT_TICK_NS) {
        return Err(ClockError::FallbackCoherence);
    }
    Ok(0)
}

pub(super) fn print_active(
    info: &ClockInfo,
    residual_ppm: u64,
    fallback_reason: Option<&'static str>,
) {
    print_clock_line("[clock] active", info, residual_ppm, fallback_reason);
}

pub(super) fn print_forced(info: &ClockInfo, residual_ppm: u64) {
    print_clock_line("[clock] forced_fallback", info, residual_ppm, None);
}

fn print_clock_line(
    prefix: &str,
    info: &ClockInfo,
    residual_ppm: u64,
    fallback_reason: Option<&'static str>,
) {
    crate::kprint!(
        "{} source={} fallback={} resolution_ns={} sub_tick={} coherence_error_ppm={}",
        prefix,
        info.source.name(),
        info.fallback,
        info.resolution_ns,
        info.sub_tick_available(),
        residual_ppm
    );
    match info.frequency_hz {
        Some(value) => crate::kprint!(" frequency_hz={}", value),
        None => crate::kprint!(" frequency_hz=unavailable"),
    }
    match info.accuracy_ppm {
        Some(value) => crate::kprint!(" accuracy_ppm={}", value),
        None => crate::kprint!(" accuracy_ppm=unavailable"),
    }
    match info.invariant_tsc {
        Some(value) => crate::kprint!(" invariant_tsc={}", value),
        None => crate::kprint!(" invariant_tsc=unavailable"),
    }
    match info.calibration_ticks {
        Some(value) => crate::kprint!(" calibration_ticks={}", value),
        None => crate::kprint!(" calibration_ticks=unavailable"),
    }
    if let Some(reason) = fallback_reason {
        crate::kprint!(" fallback_reason={}", reason);
    }
    crate::kprintln!();
}
