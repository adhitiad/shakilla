// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! System-wide wait evaluation and wakeups.
//!
//! Every wait target is resolved when a thread blocks: a process PID, a
//! `(pid, tid)` thread pair, or an event handle in a specific process's handle
//! table. Waking therefore scans all blocked threads in all processes against
//! the current process table. This covers same-process events, cross-process
//! child thread/process handles (TASK-06), and multi-object waits mixing them.

use crate::sched::thread::{ThreadState, WaitObject, WaitTarget};
use crate::syscalls::{find_process_index, Process};
use crate::win::handles::{self as ht, Handle};
use alloc::vec::Vec;
use shakilla_abi::{STATUS_INVALID_HANDLE, WAIT_OBJECT_0};

/// Observable state of one wait target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetState {
    /// The target object is in the signaled state.
    Signaled,
    /// The target exists and is not signaled yet.
    NotSignaled,
    /// The target no longer resolves (closed handle or unknown object).
    Invalid,
}

/// Outcome of evaluating one whole wait object.
pub enum WaitResult {
    /// Not all conditions hold; the thread stays blocked.
    Pending,
    /// The wait is satisfied; the value is the resume status
    /// (`WAIT_OBJECT_0` / `WAIT_OBJECT_0 + index`).
    Complete(i32),
    /// A waited handle became invalid; the wait resumes with
    /// `STATUS_INVALID_HANDLE`.
    Invalid,
}

/// Evaluate a wait target against the current process table.
pub fn target_state(processes: &[Process], target: WaitTarget) -> TargetState {
    match target {
        WaitTarget::None => TargetState::Invalid,
        WaitTarget::Process(pid) => match find_process_index(processes, pid) {
            Some(index) => {
                if processes[index].has_exited() {
                    TargetState::Signaled
                } else {
                    TargetState::NotSignaled
                }
            }
            // Wait references pin zombie entries in `reap`, so a missing
            // process target means the target no longer resolves.
            None => TargetState::Invalid,
        },
        WaitTarget::Thread { pid, tid } => match find_process_index(processes, pid) {
            Some(index) => {
                let process = &processes[index];
                match process.state.threads.iter().find(|t| t.id == tid) {
                    Some(thread) if thread.state == ThreadState::Exited => {
                        TargetState::Signaled
                    }
                    Some(_) => TargetState::NotSignaled,
                    None => TargetState::Invalid,
                }
            }
            None => TargetState::Invalid,
        },
        WaitTarget::Event { pid, handle } => match find_process_index(processes, pid) {
            Some(index) => match ht::get(&processes[index].state.handles, handle) {
                Some(Handle::Event(event)) => {
                    if event.signaled {
                        TargetState::Signaled
                    } else {
                        TargetState::NotSignaled
                    }
                }
                _ => TargetState::Invalid,
            },
            None => TargetState::Invalid,
        },
    }
}

/// Evaluate `wait` without mutating kernel state.
pub fn evaluate(processes: &[Process], wait: &WaitObject) -> WaitResult {
    let count = wait.target_count.min(64);
    if count == 0 {
        return WaitResult::Invalid;
    }
    let mut all_signaled = true;
    let mut first: Option<usize> = None;
    for (index, target) in wait.targets.iter().take(count).enumerate() {
        match target_state(processes, *target) {
            TargetState::Signaled => {
                if first.is_none() {
                    first = Some(index);
                }
            }
            TargetState::NotSignaled => all_signaled = false,
            TargetState::Invalid => return WaitResult::Invalid,
        }
    }
    if wait.wait_all {
        if all_signaled {
            WaitResult::Complete(WAIT_OBJECT_0 as i32)
        } else {
            WaitResult::Pending
        }
    } else if let Some(index) = first {
        WaitResult::Complete((WAIT_OBJECT_0 as i32) + index as i32)
    } else {
        WaitResult::Pending
    }
}

/// Wake every blocked thread in every process whose wait is now satisfied or
/// invalid. Called after any event signal, thread exit or process exit.
pub fn wake_waiters(processes: &mut [Process]) {
    let mut wakes: Vec<(usize, usize, i32)> = Vec::new();
    let mut events_to_consume: Vec<(u32, usize)> = Vec::new();
    for (process_index, process) in processes.iter().enumerate() {
        for (thread_index, thread) in process.state.threads.iter().enumerate() {
            if thread.state != ThreadState::Blocked {
                continue;
            }
            let Some(wait) = thread.wait else {
                continue;
            };
            // Deadline-only waits (`NtDelayExecution`) have no targets; they
            // are resolved by the scheduler timer, never by wake_waiters.
            if wait.target_count == 0 {
                continue;
            }
            let status = match evaluate(processes, &wait) {
                WaitResult::Complete(status_code) => {
                    // Mark auto-reset events satisfied by this wait for
                    // consumption below, so subsequent threads in this same
                    // wake_waiters call don't see the same event as signaled.
                    // Only one waiter per auto-reset event should be woken
                    // per wake_waiters call.
                    for target in wait.targets.iter().take(wait.target_count) {
                        if let WaitTarget::Event { pid, handle } = target {
                            events_to_consume.push((*pid, *handle));
                        }
                    }
                    status_code
                }
                WaitResult::Invalid => STATUS_INVALID_HANDLE,
                WaitResult::Pending => continue,
            };
            wakes.push((process_index, thread_index, status));
        }
    }
    // Consume auto-reset events that were satisfied, outside the immutable
    // borrow of `processes` used by the evaluation loop above.
    for (pid, handle) in events_to_consume {
        if let Some(index) = find_process_index(processes, pid) {
            if let Some(Handle::Event(event)) =
                ht::get_mut(&mut processes[index].state.handles, handle)
            {
                if !event.manual_reset && event.signaled {
                    event.signaled = false;
                }
            }
        }
    }
    for (process_index, thread_index, status) in wakes {
        let thread = &mut processes[process_index].state.threads[thread_index];
        thread.state = ThreadState::Ready;
        thread.wait = None;
        thread.pending_status = Some(status);
    }
}

/// Consume an auto-reset event target when a wait is satisfied immediately.
/// Manual-reset events stay signaled.
pub fn consume_auto_reset(processes: &mut [Process], target: WaitTarget) {
    if let WaitTarget::Event { pid, handle } = target {
        if let Some(index) = find_process_index(processes, pid) {
            if let Some(Handle::Event(event)) =
                ht::get_mut(&mut processes[index].state.handles, handle)
            {
                if !event.manual_reset {
                    event.signaled = false;
                }
            }
        }
    }
}