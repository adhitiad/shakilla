//! Wait syscalls: `NtWaitForSingleObject`, `NtWaitForMultipleObjects` and
//! the shared timeout decoding. Split from `threads.rs` (500-line rule):
//! this module owns the wait surface, `threads.rs` owns thread lifecycle.
//!
//! Handles are resolved to stable wait targets at block time (process PID,
//! `(pid, tid)` thread, or an event in a specific process's handle table), so
//! multi-object waits may mix events, threads and process handles, including
//! child process/thread handles owned by the caller (TASK-06).

use super::{handles as ht, user, Outcome, Process, ProcessState};
use crate::arch::interrupts::TICKS;
use crate::arch::syscall::SyscallFrame;
use crate::sched::thread::{WaitObject, WaitTarget};
use crate::sched::wake::{self, TargetState, WaitResult};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use shakilla_abi::*;

const QPC_UNITS_PER_TICK: u64 = 100_000;

fn wait_deadline(state: &ProcessState, timeout_ptr: u64) -> Result<Option<u64>, i32> {
    if timeout_ptr == 0 {
        return Ok(None);
    }
    user::check_range(&state.space, timeout_ptr, 8, false)?;
    let interval =
        user::read_u64(&state.space, timeout_ptr).map_err(|_| STATUS_ACCESS_VIOLATION)? as i64;
    let now = TICKS.load(Ordering::Relaxed);
    if interval < 0 {
        let ticks = interval
            .unsigned_abs()
            .saturating_add(QPC_UNITS_PER_TICK - 1)
            / QPC_UNITS_PER_TICK;
        Ok(Some(now.saturating_add(ticks.max(1))))
    } else if interval == 0 {
        // Poll semantics (K2): a zero timeout means "test the current state
        // and return" — the deadline is already reached, so the wait times
        // out immediately unless the object is satisfied.
        Ok(Some(now))
    } else {
        let absolute = (interval as u64) / QPC_UNITS_PER_TICK;
        Ok(Some(absolute))
    }
}

/// Resolve a handle in the calling process's table into a stable wait target.
/// Non-waitable handles (files, registry keys, standard handles) and stale or
/// invalid values yield `None`.
fn resolve_target(state: &ProcessState, current_pid: u32, handle: usize) -> Option<WaitTarget> {
    match ht::get(&state.handles, handle)? {
        ht::Handle::Thread { pid, tid } => Some(WaitTarget::Thread { pid: *pid, tid: *tid }),
        ht::Handle::Process(pid) => Some(WaitTarget::Process(*pid)),
        ht::Handle::Event(_) => Some(WaitTarget::Event {
            pid: current_pid,
            handle,
        }),
        _ => None,
    }
}

/// `NtWaitForSingleObject(HANDLE, BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
///
/// Thread, event and process handles are waitable. A signaled target returns
/// immediately; an unsatisfied wait blocks the thread with a target resolved
/// from the caller's handle table and is woken system-wide by
/// `sched::wake::wake_waiters`.
pub fn wait_for_single_object(
    processes: &mut Vec<Process>,
    current_idx: usize,
    frame: &mut SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let timeout_ptr = frame.r8;

    let (deadline, target) = {
        let process = &processes[current_idx];
        let deadline = match wait_deadline(&process.state, timeout_ptr) {
            Ok(value) => value,
            Err(status) => return Outcome::Status(status),
        };
        let Some(target) = resolve_target(&process.state, process.pid, handle) else {
            return Outcome::Status(STATUS_INVALID_HANDLE);
        };
        (deadline, target)
    };

    match wake::target_state(processes, target) {
        TargetState::Signaled => {
            wake::consume_auto_reset(processes, target);
            return Outcome::Status(STATUS_SUCCESS);
        }
        TargetState::Invalid => return Outcome::Status(STATUS_INVALID_HANDLE),
        TargetState::NotSignaled => {}
    }

    let resume_status = if deadline.is_some() {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    };
    let mut wait = WaitObject {
        targets: [WaitTarget::None; 64],
        sources: [0; 64],
        target_count: 1,
        wait_all: false,
        deadline,
        resume_status,
    };
    wait.targets[0] = target;
    wait.sources[0] = handle;
    crate::sched::block(&mut processes[current_idx].state, wait);
    Outcome::Scheduled
}

/// `NtWaitForMultipleObjects(HANDLE *Handles, ULONG Count, BOOLEAN WaitAll,
///                            PLARGE_INTEGER Timeout)` — waits on multiple
/// handles. If `WaitAll` is true, returns when all are signaled; otherwise
/// returns when any one is signaled. The return value is `WAIT_OBJECT_0 +
/// index` of the first satisfied handle (for WaitAll=FALSE) or `WAIT_OBJECT_0`
/// (WaitAll). Timeout semantics follow the same K2 convention as
/// `NtWaitForSingleObject`.
///
/// Every handle must be waitable (thread, event or process); an invalid,
/// stale or non-waitable handle fails the call with `STATUS_INVALID_HANDLE`
/// before the thread blocks.
pub fn wait_for_multiple_objects(
    processes: &mut Vec<Process>,
    current_idx: usize,
    frame: &mut SyscallFrame,
) -> Outcome {
    let handles_ptr = frame.r10 as *const usize;
    let count = frame.rdx as usize;
    let wait_all = frame.r8 != 0;
    let timeout_ptr = frame.r9;

    if count == 0 || count > 64 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    let mut handles: [usize; 64] = [0; 64];
    let mut targets = [WaitTarget::None; 64];
    let deadline;
    {
        let process = &processes[current_idx];
        let state = &process.state;
        if let Err(status) =
            user::check_range(&state.space, handles_ptr as u64, count * 8, false)
        {
            return Outcome::Status(status);
        }
        for (i, slot) in handles.iter_mut().take(count).enumerate() {
            let slot_va = (handles_ptr as u64)
                .checked_add((i as u64).saturating_mul(8))
                .unwrap_or(u64::MAX);
            *slot = match user::read_u64(&state.space, slot_va) {
                Ok(v) => v as usize,
                Err(status) => return Outcome::Status(status),
            };
            match resolve_target(state, process.pid, *slot) {
                Some(target) => targets[i] = target,
                None => return Outcome::Status(STATUS_INVALID_HANDLE),
            }
        }
        // Validate the timeout pointer before evaluating immediate
        // satisfaction so a bad pointer is never hidden by a signaled target.
        deadline = match wait_deadline(state, timeout_ptr) {
            Ok(value) => value,
            Err(status) => return Outcome::Status(status),
        };
    }

    let mut wait = WaitObject {
        targets,
        sources: handles,
        target_count: count,
        wait_all,
        deadline,
        resume_status: if deadline.is_some() {
            STATUS_TIMEOUT
        } else {
            STATUS_SUCCESS
        },
    };

    match wake::evaluate(processes, &wait) {
        WaitResult::Complete(status) => {
            if wait_all {
                for target in wait.targets.iter().take(count) {
                    wake::consume_auto_reset(processes, *target);
                }
            } else {
                let index = (status - WAIT_OBJECT_0 as i32) as usize;
                if let Some(target) = wait.targets.get(index) {
                    wake::consume_auto_reset(processes, *target);
                }
            }
            return Outcome::Status(status);
        }
        WaitResult::Invalid => return Outcome::Status(STATUS_INVALID_HANDLE),
        WaitResult::Pending => {}
    }

    crate::sched::block(&mut processes[current_idx].state, wait);
    Outcome::Scheduled
}
