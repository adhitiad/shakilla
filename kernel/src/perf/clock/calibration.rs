// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! CPUID TSC probe, PIT-tick calibration and IRQ-safe waiting helpers.
//!
//! Interrupt state contract for [`measure_interval`] and [`calibrate_tsc`]:
//! they save the caller's RFLAGS, clear IF, wait for PIT IRQ0 by briefly
//! enabling interrupts around `hlt` (`sti; hlt; cli`), and restore the saved
//! IF state before returning. Callers therefore never lose pending interrupts
//! and the boot path (`IF=0`) leaves interrupts disabled afterwards.

use super::{Config, NANOS_PER_SECOND};
use crate::arch::interrupts::{PIT_DIVISOR, PIT_INPUT_HZ, TICKS};
use crate::arch::{cpuid, rdtsc_ordered};
use core::arch::asm;
use core::sync::atomic::Ordering;

/// Calibration window: 64 PIT ticks (640 ms nominal).
const CALIBRATION_TICKS: u64 = 64;
const MIN_TSC_HZ: u64 = 1_000_000;
const MAX_TSC_HZ: u64 = 1_000_000_000_000;
const RFLAGS_IF: u64 = 1 << 9;

pub(super) struct TscProbe {
    pub(super) present: bool,
    pub(super) invariant_tsc: Option<bool>,
}

pub(super) struct Calibration {
    pub(super) frequency_hz: u64,
    pub(super) resolution_ns: u64,
    pub(super) accuracy_ppm: u32,
    pub(super) calibration_ticks: u32,
}

/// Probe CPUID for TSC presence and invariant/nonstop TSC support.
pub(super) fn probe_tsc() -> TscProbe {
    let (max_basic, _, _, _) = cpuid(0, 0);
    let present = max_basic >= 1 && (cpuid(1, 0).3 & (1 << 4) != 0);
    let (max_extended, _, _, _) = cpuid(0x8000_0000, 0);
    let invariant_tsc = if max_extended >= 0x8000_0007 {
        // CPUID.80000007H:EDX[8] reports an invariant (nonstop) TSC.
        Some(cpuid(0x8000_0007, 0).3 & (1 << 8) != 0)
    } else {
        None
    };
    TscProbe {
        present,
        invariant_tsc,
    }
}

/// Measure the calibrated TSC frequency against PIT tick edges.
///
/// The exact divisor ratio is used instead of assuming `PIT_HZ` is exact,
/// because `1_193_182 / 11_931` is 100.0069 Hz rather than 100 Hz.
pub(super) fn calibrate_tsc() -> Result<Calibration, &'static str> {
    let flags = read_rflags();
    disable_interrupts();
    let start_tick = wait_next_tick(TICKS.load(Ordering::Acquire));
    let start_tsc = rdtsc_ordered();
    let end_tick = wait_until_ticks(start_tick, CALIBRATION_TICKS);
    let end_tsc = rdtsc_ordered();
    restore_interrupts(flags);

    let elapsed_ticks = end_tick.wrapping_sub(start_tick);
    if elapsed_ticks < CALIBRATION_TICKS {
        return Err("tsc-calibration-short");
    }
    let delta_tsc = end_tsc.wrapping_sub(start_tsc);
    if delta_tsc == 0 {
        return Err("tsc-calibration-zero");
    }
    let denominator = (elapsed_ticks as u128) * (PIT_DIVISOR as u128);
    let frequency = ((delta_tsc as u128) * (PIT_INPUT_HZ as u128)) / denominator;
    if frequency < MIN_TSC_HZ as u128 || frequency > MAX_TSC_HZ as u128 {
        return Err("tsc-frequency-out-of-range");
    }
    let frequency_hz = frequency as u64;
    let resolution_ns = NANOS_PER_SECOND.div_ceil(frequency_hz).max(1);
    // Worst-case one PIT tick edge uncertainty across the calibration window,
    // relative to the PIT tick timebase. The PIT crystal itself is not
    // externally calibrated, so this is not an absolute wall-clock bound.
    let accuracy_ppm = (1_000_000u64 / elapsed_ticks).max(1) as u32;
    Ok(Calibration {
        frequency_hz,
        resolution_ns,
        accuracy_ppm,
        calibration_ticks: elapsed_ticks as u32,
    })
}

/// Measure `ticks` PIT tick intervals on `config` and return
/// `(clock_ns, observed_pit_ticks)`.
pub(super) fn measure_interval(config: &Config, ticks: u64) -> (u64, u64) {
    let flags = read_rflags();
    disable_interrupts();
    let start_tick = wait_next_tick(TICKS.load(Ordering::Acquire));
    let start_ns = config.now_ns();
    let end_tick = wait_until_ticks(start_tick, ticks);
    let end_ns = config.now_ns();
    restore_interrupts(flags);
    (
        end_ns.wrapping_sub(start_ns),
        end_tick.wrapping_sub(start_tick),
    )
}

fn wait_next_tick(previous: u64) -> u64 {
    loop {
        let now = TICKS.load(Ordering::Acquire);
        if now != previous {
            return now;
        }
        idle_until_interrupt();
    }
}

fn wait_until_ticks(start: u64, ticks: u64) -> u64 {
    loop {
        let now = TICKS.load(Ordering::Acquire);
        if now.wrapping_sub(start) >= ticks {
            return now;
        }
        idle_until_interrupt();
    }
}

/// Called with interrupts disabled. `sti` delays recognition until the next
/// instruction (`hlt`), so a tick arriving between the check and `hlt` still
/// wakes the CPU; `cli` masks interrupts again on return.
fn idle_until_interrupt() {
    // SAFETY: ring 0 with the IDT and 8259 PIC initialized; IF is clear on
    // entry. `sti; hlt; cli` wakes on the next maskable interrupt and returns
    // with IF cleared, matching the entry state.
    unsafe {
        asm!("sti", "hlt", "cli", options(nomem, nostack));
    }
}

fn read_rflags() -> u64 {
    let flags: u64;
    // SAFETY: `pushfq`/`pop` only use the current kernel stack and write the
    // output register; no flags are modified by the sequence.
    unsafe {
        asm!("pushfq", "pop {}", out(reg) flags, options(preserves_flags));
    }
    flags
}

fn disable_interrupts() {
    // SAFETY: ring 0; CLI masks maskable interrupts on the current CPU.
    unsafe {
        asm!("cli", options(nomem, nostack));
    }
}

fn restore_interrupts(flags: u64) {
    if flags & RFLAGS_IF != 0 {
        // SAFETY: restores the caller's original maskable-interrupt state.
        unsafe {
            asm!("sti", options(nomem, nostack));
        }
    } else {
        disable_interrupts();
    }
}
