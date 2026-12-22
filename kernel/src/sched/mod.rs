//! Cooperative and syscall-bound preemptive scheduler.
//!
//! Shakilla runs one or more processes, each with one or more user threads.
//! A thread yields the CPU when it blocks, exits, calls `NtYieldExecution`,
//! or when its scheduling quantum expires at a syscall boundary. Context
//! switches copy the saved user register frame into the `SyscallFrame` that
//! the syscall entry stub restores before `SYSRET`.
//!
//! When the current process has no runnable threads, the scheduler switches
//! to another process (swapping CR3 / PML4 and user GS).

use crate::arch::syscall::{set_next_user_gs, SyscallFrame};
use crate::sched::thread::{ThreadState, WaitObject};
use crate::syscalls::{Process, ProcessState};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use shakilla_abi::{STATUS_SUCCESS, WAIT_OBJECT_0};

pub mod thread;

/// Scheduler quantum in PIT ticks (100 Hz). A running thread is preempted at
/// the next syscall boundary after this many ticks.
pub const QUANTUM_TICKS: u64 = 3;

/// True when at least one other thread is eligible to run in the same process.
pub fn should_preempt(state: &ProcessState) -> bool {
    let thread = &state.threads[state.current];
    thread.state == ThreadState::Running
        && ticks().saturating_sub(thread.last_run) >= QUANTUM_TICKS
        && has_other_ready(state)
}

#[inline]
fn ticks() -> u64 {
    crate::arch::interrupts::TICKS.load(Ordering::Relaxed)
}

/// True when at least one other thread is eligible to run in the same process.
pub fn has_other_ready(state: &ProcessState) -> bool {
    state
        .threads
        .iter()
        .enumerate()
        .any(|(index, thread)| index != state.current && thread.is_ready())
}

/// Find a ready thread index within a single process state.
fn find_ready_in_state(state: &ProcessState, current: usize) -> Option<usize> {
    let count = state.threads.len();
    if count == 0 {
        return None;
    }
    let start = (current + 1) % count;
    for offset in 0..count {
        let index = (start + offset) % count;
        if state.threads[index].is_ready() {
            return Some(index);
        }
    }
    // Fall back to the current thread when it is the only runnable one.
    if state.threads[current].is_ready() {
        Some(current)
    } else {
        None
    }
}

/// Save the current frame, choose the next runnable thread and load its context
/// into `frame`. The caller must return through the syscall entry stub, which
/// restores the loaded registers and executes `SYSRET`.
///
/// Returns `Some((root, index))` when the process changed (new PML4 root and
/// new current process index), or `None` when staying in the same process.
pub fn schedule(
    processes: &mut [Process],
    current_idx: &mut usize,
    frame: &mut SyscallFrame,
) -> Option<u64> {
    // Save current frame into the current process's current thread.
    {
        let state = &mut processes[*current_idx].state;
        state.threads[state.current].frame = *frame;
        if state.threads[state.current].state == ThreadState::Running {
            state.threads[state.current].state = ThreadState::Ready;
        }
    }

    loop {
        // Try the current process first.
        {
            let state = &mut processes[*current_idx].state;
            if let Some(index) = find_ready_in_state(state, state.current) {
                load_thread(state, index, frame);
                return None;
            }
        }

        // Try other processes.
        let found = processes.iter_mut().enumerate().find_map(|(i, p)| {
            if i == *current_idx {
                return None;
            }
            let pstate = &mut p.state;
            find_ready_in_state(pstate, pstate.current).map(|index| (i, pstate.space.root, index))
        });

        if let Some((new_idx, root, thread_idx)) = found {
            *current_idx = new_idx;
            let state = &mut processes[*current_idx].state;
            load_thread(state, thread_idx, frame);
            return Some(root);
        }

        // No runnable thread in any process. Check timed waits.
        let now = ticks();
        let mut woke = false;
        for p in processes.iter_mut() {
            for thread in &mut p.state.threads {
                if let ThreadState::Blocked = thread.state {
                    if let Some(wait) = thread.wait {
                        if let Some(deadline) = wait.deadline {
                            if deadline <= now {
                                thread.state = ThreadState::Ready;
                                thread.frame.rax = wait.resume_status as u32 as u64;
                                thread.wait = None;
                                woke = true;
                            }
                        }
                    }
                }
            }
        }
        if woke {
            continue;
        }

        // Find the nearest deadline across all processes.
        if let Some(deadline) = processes
            .iter()
            .flat_map(|p| &p.state.threads)
            .filter_map(|thread| match thread.state {
                ThreadState::Blocked => thread.wait?.deadline,
                _ => None,
            })
            .min()
        {
            wait_until(deadline);
            continue;
        }

        // No runnable thread and no timed wait: end the run.
        crate::syscalls::process::exit_process(0);
    }
}

/// Load a thread's saved context into `frame` and prepare user GS.
fn load_thread(state: &mut ProcessState, index: usize, frame: &mut SyscallFrame) {
    let thread = &mut state.threads[index];
    thread.state = ThreadState::Running;
    thread.last_run = ticks();
    thread.wait = None;
    state.current = index;
    *frame = thread.frame;
    set_next_user_gs(thread.teb);
}

fn wait_until(deadline: u64) {
    // SAFETY: IDT/PIC are initialized before user mode starts. Interrupts are
    // enabled only around the halt loop and masked again before returning.
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
    }
    while ticks() < deadline {
        crate::arch::hlt();
    }
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }
}

/// Mark the current thread Blocked on `wait`. The handler returns
/// `Outcome::Scheduled` and dispatch then calls [`schedule`], which picks
/// the next runnable thread — in this process **or in another one** (a
/// cross-process switch must never end the run while another process has
/// work). Waking paths (`wake_handle`, `wake_process`, deadline wakes) set
/// the resumed thread's status in its saved frame; `schedule` overwrites
/// the saved frame with the live one, so no status write is needed here.
pub fn block(state: &mut ProcessState, wait: WaitObject) {
    let current = state.current;
    state.threads[current].state = ThreadState::Blocked;
    state.threads[current].wait = Some(wait);
}

/// Wake every thread blocked on `handle`.
///
/// Single-object waiters match the handle directly and resume with
/// `STATUS_SUCCESS` (= `WAIT_OBJECT_0`). Multi-object waiters from
/// `NtWaitForMultipleObjects` are re-evaluated against their whole set
/// (K1): a `WaitAll` waiter wakes with `WAIT_OBJECT_0` once every handle is
/// satisfied; a wait-any waiter wakes with `WAIT_OBJECT_0 + index` of the
/// first satisfied handle.
pub fn wake_handle(state: &mut ProcessState, handle: usize) {
    // Auto-reset events are consumed by the first waiter.
    if let Some(crate::win::handles::Handle::Event(event)) =
        crate::win::handles::get(&state.handles, handle)
    {
        if !event.manual_reset {
            if let Some(crate::win::handles::Handle::Event(slot)) =
                crate::win::handles::get_mut(&mut state.handles, handle)
            {
                slot.signaled = false;
            }
        }
    }
    // Evaluate the waiters first (immutable borrow), then apply (mutable).
    let mut wakes: Vec<(usize, u64)> = Vec::new();
    for (index, thread) in state.threads.iter().enumerate() {
        if thread.state != ThreadState::Blocked {
            continue;
        }
        let Some(wait) = thread.wait else {
            continue;
        };
        if wait.handle == Some(handle) {
            wakes.push((index, STATUS_SUCCESS as u32 as u64));
        } else if let Some(handles) = wait.handles {
            let signaled = |i: usize| {
                crate::syscalls::waits::is_handle_signaled(state, handles[i])
            };
            if wait.wait_all {
                if (0..wait.handle_count).all(signaled) {
                    wakes.push((index, WAIT_OBJECT_0 as u32 as u64));
                }
            } else if let Some(first) = (0..wait.handle_count).position(signaled) {
                wakes.push((index, (WAIT_OBJECT_0 + first as u32) as u64));
            }
        }
    }
    for (index, status) in wakes {
        let thread = &mut state.threads[index];
        thread.state = ThreadState::Ready;
        thread.wait = None;
        thread.frame.rax = status;
    }
}

/// Wake every thread — in any process — blocked on the given process index
/// with `STATUS_SUCCESS`. Called when a process terminates so that parents
/// waiting on the `NtCreateProcess` process handle resume; a per-process
/// handle table cannot express this wake, hence the system-wide scan (K3).
pub fn wake_process(processes: &mut [Process], terminated_idx: usize) {
    for process in processes.iter_mut() {
        for thread in &mut process.state.threads {
            if thread.state != ThreadState::Blocked {
                continue;
            }
            if let Some(wait) = thread.wait {
                if wait.process == Some(terminated_idx) {
                    thread.state = ThreadState::Ready;
                    thread.wait = None;
                    thread.frame.rax = STATUS_SUCCESS as u32 as u64;
                }
            }
        }
    }
}
