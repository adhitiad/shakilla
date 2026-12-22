//! Wait syscalls: `NtWaitForSingleObject`, `NtWaitForMultipleObjects` and
//! the shared timeout decoding. Split from `threads.rs` (500-line rule):
//! this module owns the wait surface, `threads.rs` owns thread lifecycle.

use super::{handles as ht, user, Outcome, Process, ProcessState};
use crate::arch::interrupts::TICKS;
use crate::arch::syscall::SyscallFrame;
use crate::sched::thread::{ThreadState, WaitObject};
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

/// `NtWaitForSingleObject(HANDLE, BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
///
/// Thread, event and process handles are waitable. Waiting on an exited
/// thread, a signaled event, or a process whose threads have all exited
/// returns immediately. A process wait blocks until that process terminates
/// and is woken system-wide by `sched::wake_process` (K3).
pub fn wait_for_single_object(
    processes: &mut Vec<Process>,
    current_idx: usize,
    frame: &mut SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let timeout_ptr = frame.r8;

    // Immutable phase: decode the deadline and check whether the object is
    // already satisfied. Process handles resolve across the whole table.
    let (deadline, waited_process) = {
        let state = &processes[current_idx].state;
        let deadline = match wait_deadline(state, timeout_ptr) {
            Ok(value) => value,
            Err(status) => return Outcome::Status(status),
        };
        let process_index = match ht::get(&state.handles, handle) {
            Some(ht::Handle::Thread(index)) => {
                if state.threads.get(*index).map(|t| t.state) == Some(ThreadState::Exited) {
                    return Outcome::Status(STATUS_SUCCESS);
                }
                None
            }
            Some(ht::Handle::Event(event)) => {
                if event.signaled {
                    return Outcome::Status(STATUS_SUCCESS);
                }
                None
            }
            Some(ht::Handle::Process(index)) => {
                let all_exited = processes
                    .get(*index)
                    .map(|p| p.state.threads.iter().all(|t| t.state == ThreadState::Exited))
                    .unwrap_or(true);
                if all_exited {
                    return Outcome::Status(STATUS_SUCCESS);
                }
                Some(*index)
            }
            _ => return Outcome::Status(STATUS_INVALID_HANDLE),
        };
        (deadline, process_index)
    };

    let resume_status = if deadline.is_some() {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    };
    crate::sched::block(
        &mut processes[current_idx].state,
        WaitObject {
            handle: Some(handle),
            handles: None,
            handle_count: 0,
            wait_all: false,
            process: waited_process,
            deadline,
            resume_status,
        },
    );
    Outcome::Scheduled
}

/// Returns `true` when `handle` is already satisfied: an exited thread or a
/// signaled event. Process handles are not multi-waitable (see
/// `wait_for_multiple_objects`) and report `false` here.
pub(crate) fn is_handle_signaled(state: &ProcessState, handle: usize) -> bool {
    match ht::get(&state.handles, handle) {
        Some(ht::Handle::Thread(index)) => {
            state.threads[*index].state == ThreadState::Exited
        }
        Some(ht::Handle::Event(event)) => event.signaled,
        _ => false,
    }
}

/// `NtWaitForMultipleObjects(HANDLE *Handles, ULONG Count, BOOLEAN WaitAll,
///                            ULONG Milliseconds)` — waits on multiple handles.
/// If `WaitAll` is true, returns when all are signaled; otherwise returns when
/// any one is signaled. The return value is WAIT_OBJECT_0 + index of the first
/// satisfied handle (for WaitAll=FALSE) or WAIT_OBJECT_0 (for WaitAll=TRUE).
pub fn wait_for_multiple_objects(
    state: &mut ProcessState,
    frame: &mut SyscallFrame,
) -> Outcome {
    let handles_ptr = frame.r10 as *const usize;
    let count = frame.rdx as usize;
    let wait_all = frame.r8 != 0;
    let timeout_ptr = frame.r9;

    if count == 0 || count > 64 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(
        &state.space,
        handles_ptr as u64,
        count * 8,
        false,
    ) {
        return Outcome::Status(status);
    }

    let mut handles: [usize; 64] = [0; 64];
    for (i, slot) in handles.iter_mut().take(count).enumerate() {
        *slot = unsafe {
            match user::read_u64(&state.space, handles_ptr.add(i) as u64) {
                Ok(v) => v as usize,
                Err(status) => return Outcome::Status(status),
            }
        };
    }

    // Process handles are not waitable here: a blocked multi-object waiter
    // is only woken through this process's handle table, so a
    // cross-process wait could never be released. Reject them explicitly
    // instead of blocking forever (K3 scope; process waits in multi-object
    // sets are a TASK-06 follow-up).
    for h in handles.iter().take(count) {
        if matches!(ht::get(&state.handles, *h), Some(ht::Handle::Process(_))) {
            return Outcome::Status(STATUS_NOT_SUPPORTED);
        }
    }

    // Check for immediate satisfaction.
    if wait_all {
        if handles.iter().take(count).all(|h| is_handle_signaled(state, *h)) {
            return Outcome::Status(WAIT_OBJECT_0 as i32);
        }
    } else {
        for (i, h) in handles.iter().take(count).enumerate() {
            if is_handle_signaled(state, *h) {
                return Outcome::Status((WAIT_OBJECT_0 as i32) + (i as i32));
            }
        }
    }

    let deadline = match wait_deadline(state, timeout_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    let resume_status = if deadline.is_some() {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    };
    crate::sched::block(
        state,
        WaitObject {
            handle: None,
            handles: Some(handles),
            handle_count: count,
            wait_all,
            process: None,
            deadline,
            resume_status,
        },
    );
    Outcome::Scheduled
}