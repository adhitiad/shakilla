// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Monotonic performance clock with a tested PIT fallback (TASK-17 Phase A).
//!
//! Primary source: the ordered TSC calibrated against the 100 Hz PIT tick
//! counter during boot. `rdtsc_ordered` executes `lfence; rdtsc`, so reads are
//! non-decreasing on a stable TSC and short intervals do not absorb an
//! unrelated instruction stream. The TSC is used only after calibration and
//! the monotonicity/coherence self-tests pass; otherwise the clock falls back
//! to counting PIT IRQ ticks with 10 ms resolution and no sub-tick support.
//!
//! Contract:
//! - `init` runs once on the bootstrap processor before SMP starts and before
//!   the rest of boot enables interrupts permanently.
//! - `now_ns` returns nanoseconds since clock initialization. It never goes
//!   backwards within the active source and saturates at `u64::MAX`; before
//!   `init` it returns 0, which is not a valid measurement.
//! - `info` reports the active source, resolution, accuracy metadata and
//!   whether the low-resolution PIT fallback is active.
//! - No user-mode read path exists. A future privileged ABI needs an explicit
//!   task decision (see the performance subsystem note).

mod calibration;
mod selftest;

use crate::arch::interrupts::TICKS;
use crate::arch::rdtsc_ordered;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};

pub use crate::arch::interrupts::PIT_HZ;

/// Duration of one nominal PIT tick in nanoseconds (10 ms).
pub const PIT_TICK_NS: u64 = 1_000_000_000 / PIT_HZ;
pub(super) const NANOS_PER_SECOND: u64 = 1_000_000_000;

const SOURCE_UNINIT: u8 = 0;
const SOURCE_TSC: u8 = 1;
const SOURCE_PIT: u8 = 2;

static SOURCE: AtomicU8 = AtomicU8::new(SOURCE_UNINIT);
static FREQUENCY_HZ: AtomicU64 = AtomicU64::new(0);
static EPOCH_TSC: AtomicU64 = AtomicU64::new(0);
static EPOCH_TICKS: AtomicU64 = AtomicU64::new(0);
static RESOLUTION_NS: AtomicU64 = AtomicU64::new(PIT_TICK_NS);
/// Zero encodes `None`: a real calibrated accuracy bound is always >= 1 ppm.
static ACCURACY_PPM: AtomicU32 = AtomicU32::new(0);
/// Zero = not reported, one = false, two = true.
static INVARIANT_TSC: AtomicU8 = AtomicU8::new(0);
static CALIBRATION_TICKS_STORED: AtomicU32 = AtomicU32::new(0);

/// Active monotonic clock source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClockSource {
    Tsc,
    Pit,
}

impl ClockSource {
    /// Stable name used in logs and the metric schema.
    pub const fn name(self) -> &'static str {
        match self {
            ClockSource::Tsc => "tsc",
            ClockSource::Pit => "pit",
        }
    }

    const fn code(self) -> u8 {
        match self {
            ClockSource::Tsc => SOURCE_TSC,
            ClockSource::Pit => SOURCE_PIT,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            SOURCE_TSC => Some(ClockSource::Tsc),
            SOURCE_PIT => Some(ClockSource::Pit),
            _ => None,
        }
    }
}

/// Snapshot of the active clock's metadata.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClockInfo {
    pub source: ClockSource,
    /// True when the active source is the low-resolution PIT fallback.
    pub fallback: bool,
    /// Calibrated TSC frequency, or `None` for the PIT fallback.
    pub frequency_hz: Option<u64>,
    /// Smallest conversion step in nanoseconds (10 ms for the PIT fallback).
    pub resolution_ns: u64,
    /// Calibration uncertainty bound in ppm relative to the PIT tick
    /// timebase, or `None` when unavailable (PIT fallback). The PIT crystal
    /// itself is not externally calibrated, so this is not wall-clock
    /// traceability.
    pub accuracy_ppm: Option<u32>,
    /// CPUID invariant/nonstop TSC bit when the extended leaf reports it.
    pub invariant_tsc: Option<bool>,
    /// Number of PIT ticks used for calibration.
    pub calibration_ticks: Option<u32>,
}

impl ClockInfo {
    /// True when intervals shorter than one PIT tick can be measured.
    pub const fn sub_tick_available(&self) -> bool {
        self.resolution_ns < PIT_TICK_NS
    }
}

/// Clock self-test failure. Calibration failure alone falls back to the PIT;
/// these errors mean both the selected source and the fallback failed checks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClockError {
    Monotonicity,
    Coherence,
    FallbackMonotonicity,
    FallbackCoherence,
    FallbackMetadata,
    Publication,
}

#[derive(Clone, Copy)]
struct Config {
    source: ClockSource,
    epoch_tsc: u64,
    epoch_ticks: u64,
    frequency_hz: u64,
    resolution_ns: u64,
    accuracy_ppm: Option<u32>,
    invariant_tsc: Option<bool>,
    calibration_ticks: Option<u32>,
}

impl Config {
    fn from_calibration(
        calibration: calibration::Calibration,
        invariant_tsc: Option<bool>,
    ) -> Self {
        Self {
            source: ClockSource::Tsc,
            epoch_tsc: rdtsc_ordered(),
            epoch_ticks: 0,
            frequency_hz: calibration.frequency_hz,
            resolution_ns: calibration.resolution_ns,
            accuracy_ppm: Some(calibration.accuracy_ppm),
            invariant_tsc,
            calibration_ticks: Some(calibration.calibration_ticks),
        }
    }

    fn pit() -> Self {
        Self {
            source: ClockSource::Pit,
            epoch_tsc: 0,
            epoch_ticks: TICKS.load(Ordering::Acquire),
            frequency_hz: 0,
            resolution_ns: PIT_TICK_NS,
            accuracy_ppm: None,
            invariant_tsc: None,
            calibration_ticks: None,
        }
    }

    fn info(&self) -> ClockInfo {
        ClockInfo {
            source: self.source,
            fallback: self.source == ClockSource::Pit,
            frequency_hz: match self.source {
                ClockSource::Tsc => Some(self.frequency_hz),
                ClockSource::Pit => None,
            },
            resolution_ns: self.resolution_ns,
            accuracy_ppm: self.accuracy_ppm,
            invariant_tsc: self.invariant_tsc,
            calibration_ticks: self.calibration_ticks,
        }
    }

    fn now_ns(&self) -> u64 {
        match self.source {
            ClockSource::Tsc => {
                if self.frequency_hz == 0 {
                    return 0;
                }
                let cycles = rdtsc_ordered().wrapping_sub(self.epoch_tsc);
                saturate_to_u64(
                    ((cycles as u128) * (NANOS_PER_SECOND as u128)) / self.frequency_hz as u128,
                )
            }
            ClockSource::Pit => TICKS
                .load(Ordering::Acquire)
                .wrapping_sub(self.epoch_ticks)
                .saturating_mul(PIT_TICK_NS),
        }
    }
}

/// Initialize the performance clock and run the self-tests.
///
/// Idempotent: a second call returns the already published metadata without
/// rerunning the tests. On success the log contains the source metadata and
/// the markers `CLOCK_OK` and `CLOCK_FALLBACK_OK`.
pub fn init() -> Result<ClockInfo, ClockError> {
    if let Some(info) = active_info() {
        return Ok(info);
    }
    if now_ns() != 0 {
        return Err(ClockError::Publication);
    }

    let probe = calibration::probe_tsc();
    let mut fallback_reason = if probe.present {
        "tsc-calibration-failed"
    } else {
        "cpuid-tsc-not-reported"
    };
    let mut selected_tsc: Option<(Config, u64)> = None;

    if probe.present {
        // CPUID.80000007H:EDX[8] is recorded in the metadata as a trust
        // signal; boot environments such as QEMU's default CPU model leave
        // it clear. Selection still relies on calibration plus the
        // monotonicity and PIT-coherence self-tests below, and falls back to
        // the PIT timestamp when any check fails.
        match calibration::calibrate_tsc() {
            Ok(calibration) => {
                let candidate = Config::from_calibration(calibration, probe.invariant_tsc);
                if !selftest::monotonic(&candidate) {
                    fallback_reason = "tsc-monotonicity-selftest-failed";
                } else {
                    match selftest::coherence(&candidate) {
                        Ok(residual_ppm) => selected_tsc = Some((candidate, residual_ppm)),
                        Err(_) => fallback_reason = "tsc-coherence-selftest-failed",
                    }
                }
            }
            Err(reason) => fallback_reason = reason,
        }
    }

    let (active, residual_ppm, active_fallback_reason) = match selected_tsc {
        Some((config, residual)) => (config, residual, None),
        None => {
            let candidate = Config::pit();
            if !selftest::monotonic(&candidate) {
                return Err(ClockError::Monotonicity);
            }
            let residual = selftest::coherence(&candidate).map_err(|_| ClockError::Coherence)?;
            (candidate, residual, Some(fallback_reason))
        }
    };

    // The forced-fallback run always executes, even when the TSC is active, so
    // the degraded metadata and 10 ms resolution stay covered by every boot.
    let forced_fallback = Config::pit();
    let fallback_residual = selftest::fallback(&forced_fallback)?;

    publish(&active);
    if info() != Some(active.info()) {
        return Err(ClockError::Publication);
    }
    let first = now_ns();
    let second = now_ns();
    if second < first {
        return Err(ClockError::Monotonicity);
    }

    selftest::print_active(&active.info(), residual_ppm, active_fallback_reason);
    selftest::print_forced(&forced_fallback.info(), fallback_residual);
    crate::kprintln!("CLOCK_OK");
    crate::kprintln!("CLOCK_FALLBACK_OK");
    Ok(active.info())
}

/// Metadata for the active clock, or `None` before [`init`] publishes one.
pub fn info() -> Option<ClockInfo> {
    active_info()
}

/// Monotonic nanoseconds since clock initialization.
///
/// Returns 0 before [`init`], which is not a valid measurement; callers must
/// initialize the clock first. The PIT fallback advances only on 10 ms ticks.
/// The function is lock-free and safe to call from IRQ and normal context.
pub fn now_ns() -> u64 {
    match ClockSource::from_code(SOURCE.load(Ordering::Acquire)) {
        Some(ClockSource::Tsc) => {
            let frequency_hz = FREQUENCY_HZ.load(Ordering::Relaxed);
            if frequency_hz == 0 {
                return 0;
            }
            let epoch = EPOCH_TSC.load(Ordering::Relaxed);
            let cycles = rdtsc_ordered().wrapping_sub(epoch);
            saturate_to_u64(((cycles as u128) * (NANOS_PER_SECOND as u128)) / frequency_hz as u128)
        }
        Some(ClockSource::Pit) => {
            let epoch = EPOCH_TICKS.load(Ordering::Relaxed);
            TICKS
                .load(Ordering::Acquire)
                .wrapping_sub(epoch)
                .saturating_mul(PIT_TICK_NS)
        }
        None => 0,
    }
}

fn publish(config: &Config) {
    FREQUENCY_HZ.store(config.frequency_hz, Ordering::Relaxed);
    EPOCH_TSC.store(config.epoch_tsc, Ordering::Relaxed);
    EPOCH_TICKS.store(config.epoch_ticks, Ordering::Relaxed);
    RESOLUTION_NS.store(config.resolution_ns, Ordering::Relaxed);
    ACCURACY_PPM.store(config.accuracy_ppm.unwrap_or(0), Ordering::Relaxed);
    INVARIANT_TSC.store(encode_invariant(config.invariant_tsc), Ordering::Relaxed);
    CALIBRATION_TICKS_STORED.store(config.calibration_ticks.unwrap_or(0), Ordering::Relaxed);
    SOURCE.store(config.source.code(), Ordering::Release);
}

fn active_info() -> Option<ClockInfo> {
    let source = ClockSource::from_code(SOURCE.load(Ordering::Acquire))?;
    let accuracy = ACCURACY_PPM.load(Ordering::Relaxed);
    let calibration = CALIBRATION_TICKS_STORED.load(Ordering::Relaxed);
    Some(ClockInfo {
        source,
        fallback: source == ClockSource::Pit,
        frequency_hz: match source {
            ClockSource::Tsc => Some(FREQUENCY_HZ.load(Ordering::Relaxed)),
            ClockSource::Pit => None,
        },
        resolution_ns: RESOLUTION_NS.load(Ordering::Relaxed),
        accuracy_ppm: if accuracy == 0 { None } else { Some(accuracy) },
        invariant_tsc: decode_invariant(INVARIANT_TSC.load(Ordering::Relaxed)),
        calibration_ticks: if calibration == 0 {
            None
        } else {
            Some(calibration)
        },
    })
}

fn encode_invariant(value: Option<bool>) -> u8 {
    match value {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

fn decode_invariant(code: u8) -> Option<bool> {
    match code {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

fn saturate_to_u64(value: u128) -> u64 {
    value.min(u64::MAX as u128) as u64
}
