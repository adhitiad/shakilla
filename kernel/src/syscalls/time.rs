//! Clock and wait syscalls: NtQueryPerformanceCounter and NtDelayExecution.
//!
//! The PIT runs at 100 Hz, so one timer tick is 10 ms = 100,000 units of
//! 100 ns. The performance counter reports a 10 MHz virtual frequency.

use super::{user, Outcome, ProcessState};
use crate::arch::interrupts::TICKS;
use crate::arch::syscall::SyscallFrame;
use crate::sched::thread::{WaitObject, WaitTarget};
use core::sync::atomic::Ordering;
use shakilla_abi::*;

const PIT_HZ: u64 = 100;
const QPC_FREQUENCY: u64 = 10_000_000;
const UNITS_PER_TICK: u64 = QPC_FREQUENCY / PIT_HZ; // 100,000

/// `NtQueryPerformanceCounter(PLARGE_INTEGER Counter, PLARGE_INTEGER Frequency)`
pub fn query_performance_counter(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let counter_ptr = frame.r10;
    let frequency_ptr = frame.rdx;
    if counter_ptr != 0 {
        if let Err(status) = user::check_range(&state.space, counter_ptr, 8, true) {
            return Outcome::Status(status);
        }
    }
    if frequency_ptr != 0 {
        if let Err(status) = user::check_range(&state.space, frequency_ptr, 8, true) {
            return Outcome::Status(status);
        }
    }
    let counter = TICKS.load(Ordering::Relaxed).saturating_mul(UNITS_PER_TICK);
    if counter_ptr != 0 {
        if let Err(status) = user::write_u64(&state.space, counter_ptr, counter) {
            return Outcome::Status(status);
        }
    }
    if frequency_ptr != 0 {
        if let Err(status) = user::write_u64(&state.space, frequency_ptr, QPC_FREQUENCY) {
            return Outcome::Status(status);
        }
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`
///
/// A negative interval is relative to now; a positive interval is an absolute
/// tick count; zero yields immediately. The calling thread blocks and the
/// scheduler runs another thread until the deadline.
pub fn delay_execution(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    // NULL interval is accepted as zero (no delay). Avoids rejecting a benign
    // NULL pointer; we do not support indefinite alertable waits.
    let interval = if frame.rdx == 0 {
        0
    } else {
        match user::read_u64(&state.space, frame.rdx) {
            Ok(value) => value as i64,
            Err(status) => return Outcome::Status(status),
        }
    };
    let now = TICKS.load(Ordering::Relaxed);
    let deadline = if interval < 0 {
        let ticks = interval
            .unsigned_abs()
            .saturating_add(UNITS_PER_TICK - 1)
            / UNITS_PER_TICK;
        now.saturating_add(ticks.max(1))
    } else if interval > 0 {
        let absolute = (interval as u64) / UNITS_PER_TICK;
        if absolute <= now {
            return Outcome::Status(STATUS_SUCCESS);
        }
        absolute
    } else {
        return Outcome::Status(STATUS_SUCCESS);
    };

    crate::sched::block(
        state,
        WaitObject {
            targets: [WaitTarget::None; 64],
            sources: [0; 64],
            target_count: 0,
            wait_all: false,
            deadline: Some(deadline),
            resume_status: STATUS_SUCCESS,
        },
    );
    Outcome::Scheduled
}
