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
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub mod thread;
pub mod wake;

/// Scheduler quantum in PIT ticks (100 Hz). A running thread is preempted at
/// the next syscall boundary after this many ticks, or by the timer interrupt.
pub const QUANTUM_TICKS: u64 = 3;

/// Per-CPU scheduler counters for diagnostics and race analysis.
///
/// Each entry is padded to a full cache line: every CPU increments its own
/// counters on every dispatch and preemption, so without padding two CPUs'
/// counters would share one line and bounce it between cores. Quantitative
/// validation belongs to TASK-16 Phase E.
///
/// Context switches are counted when a different thread (or process) is selected,
/// not when the same thread continues on a quantum. Preemptions count only when
/// the interrupted thread is descheduled.
#[repr(align(64))]
pub struct SchedulerStats {
    /// Context loads performed by the scheduler.
    pub dispatches: AtomicU64,
    /// Rotations that switched away from the interrupted thread.
    pub preemptions: AtomicU64,
    /// Scheduler context switches (thread or process change).
    pub context_switches: AtomicU64,
}

impl SchedulerStats {
    pub const fn new() -> Self {
        Self {
            dispatches: AtomicU64::new(0),
            preemptions: AtomicU64::new(0),
            context_switches: AtomicU64::new(0),
        }
    }
}

static SCHEDULER_STATS: [SchedulerStats; crate::arch::MAX_CPUS] =
    [const { SchedulerStats::new() }; crate::arch::MAX_CPUS];

/// Counters for one logical CPU.
pub fn stats(cpu: usize) -> &'static SchedulerStats {
    &SCHEDULER_STATS[cpu]
}

/// True when the running thread of `state` has used its quantum.
pub fn quantum_expired(state: &ProcessState) -> bool {
    let thread = &state.threads[state.current];
    thread.state == ThreadState::Running
        && ticks().saturating_sub(thread.last_run) >= QUANTUM_TICKS
}

/// True when the running thread should be rotated at a syscall boundary:
/// quantum expired and another thread of the process is ready.
pub fn should_preempt(state: &ProcessState) -> bool {
    quantum_expired(state) && has_other_ready(state)
}

#[inline]
pub(crate) fn ticks() -> u64 {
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

/// Find the ready thread of a process to run next: highest priority wins,
/// ties are broken round-robin starting after `current` (so the current
/// thread is only re-selected when nothing else has at least its priority).
fn find_ready_in_state(state: &ProcessState, current: usize) -> Option<usize> {
    let count = state.threads.len();
    if count == 0 {
        return None;
    }
    let mut best: Option<usize> = None;
    for index in (0..count).map(|offset| (current + 1 + offset) % count) {
        let thread = &state.threads[index];
        if !thread.is_ready() {
            continue;
        }
        match best {
            Some(best_index) if state.threads[best_index].priority >= thread.priority => {}
            _ => best = Some(index),
        }
    }
    best
}

/// Result of a scheduling point.
pub enum ScheduleResult {
    /// The same process (and usually the same thread) continues.
    Same,
    /// Another process was selected; its PML4 root must be loaded.
    Switched(u64),
    /// Nothing is runnable on this CPU right now: enter the idle loop.
    Idle,
}

/// Save the current frame, choose the next runnable thread and load its context
/// into `frame`. The caller must return through the syscall entry stub, which
/// restores the loaded registers and executes `SYSRET`.
pub fn schedule(
    processes: &mut [Process],
    current_idx: &mut usize,
    frame: &mut SyscallFrame,
    cpu: usize,
) -> ScheduleResult {
    save_current(processes, *current_idx, frame, cpu);

    loop {
        // Try the current process first.
        {
            let state = &mut processes[*current_idx].state;
            if let Some(index) = find_ready_in_state(state, state.current) {
                // Thread switch within the same process counts as a context switch.
                if index != state.current {
                    SCHEDULER_STATS[cpu]
                        .context_switches
                        .fetch_add(1, Ordering::Relaxed);
                }
                load_thread(state, index, frame, ReturnPath::Syscall, cpu);
                return ScheduleResult::Same;
            }
        }

        // Try other processes, skipping ones another CPU is running.
        let found = processes.iter_mut().enumerate().find_map(|(i, p)| {
            if i == *current_idx || p.state.owner.is_some() {
                return None;
            }
            let pstate = &mut p.state;
            find_ready_in_state(pstate, pstate.current).map(|index| (i, pstate.space.root, index))
        });

        if let Some((new_idx, root, thread_idx)) = found {
            // Cross-process switch: count as a context switch.
            *current_idx = new_idx;
            let state = &mut processes[*current_idx].state;
            SCHEDULER_STATS[cpu]
                .context_switches
                .fetch_add(1, Ordering::Relaxed);
            load_thread(state, thread_idx, frame, ReturnPath::Syscall, cpu);
            return ScheduleResult::Switched(root);
        }

        // No runnable thread in any process. Check timed waits.
        if wake_expired(processes, ticks()) {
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
            // With more than one CPU the idle loop keeps the system running
            // while deadlines expire on the timer, so a CPU never sleeps
            // inside the scheduler holding the process-table lock.
            if cpu > 0 || crate::arch::smp::online_cpus() > 1 {
                return ScheduleResult::Idle;
            }
            wait_until(deadline);
            continue;
        }

        // Another CPU is still running a process: this CPU goes idle and
        // resumes when that work finishes.
        if processes
            .iter()
            .enumerate()
            .any(|(i, p)| i != *current_idx && p.state.owner.is_some())
        {
            return ScheduleResult::Idle;
        }

        // No runnable thread and no timed wait: end the run.
        crate::syscalls::process::exit_process(0);
    }
}

/// Highest-priority ready thread of one process (first index wins ties).
fn best_ready_thread(state: &ProcessState) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (index, thread) in state.threads.iter().enumerate() {
        if !thread.is_ready() {
            continue;
        }
        if best.is_none_or(|b| thread.priority > state.threads[b].priority) {
            best = Some(index);
        }
    }
    best
}

fn find_any_ready_from(processes: &[Process], start: usize) -> Option<(usize, usize)> {
    let count = processes.len();
    if count == 0 {
        return None;
    }
    let mut best: Option<(usize, usize, i32)> = None;
    for offset in 0..count {
        let pi = (start + offset) % count;
        let state = &processes[pi].state;
        if state.owner.is_some() {
            continue;
        }
        let Some(ti) = best_ready_thread(state) else {
            continue;
        };
        let priority = state.threads[ti].priority;
        if best.is_none_or(|(_, _, best_priority)| priority > best_priority) {
            best = Some((pi, ti, priority));
        }
    }
    best.map(|(pi, ti, _)| (pi, ti))
}

/// Round-robin cursor for idle CPUs claiming work, so parallel wakeups spread
/// across processes instead of always taking the first one. Only accessed
/// under the process-table lock.
static CLAIM_CURSOR: AtomicUsize = AtomicUsize::new(0);

/// Claim work for an idle CPU: scan for the highest-priority ready thread of
/// any unowned process, starting at a global cursor that advances after each
/// claim so concurrent idle CPUs pick different processes.
pub fn claim_any_ready(processes: &[Process]) -> Option<(usize, usize)> {
    let count = processes.len();
    if count == 0 {
        return None;
    }
    let start = CLAIM_CURSOR.load(Ordering::Relaxed) % count;
    let found = find_any_ready_from(processes, start);
    if let Some((pi, _)) = found {
        CLAIM_CURSOR.store((pi + 1) % count, Ordering::Relaxed);
    }
    found
}



/// Start thread `ti` of process `pi` on `cpu` from an interrupt/idle context.
/// Fills `frame` with the thread context and returns the PML4 root to load.
pub fn start_thread(
    processes: &mut [Process],
    pi: usize,
    ti: usize,
    frame: &mut SyscallFrame,
    cpu: usize,
) -> u64 {
    let state = &mut processes[pi].state;
    let root = state.space.root;
    load_thread(state, ti, frame, ReturnPath::Interrupt, cpu);
    root
}

/// Save the outgoing thread's live context: register frame and x87/SSE state.
/// Preemption can interrupt arbitrary user code, so the FPU registers belong
/// to the thread being switched away from.
fn save_current(
    processes: &mut [Process],
    current_idx: usize,
    frame: &mut SyscallFrame,
    cpu: usize,
) {
    let state = &mut processes[current_idx].state;
    // The process stops running on this CPU; another CPU may pick it up once
    // this thread is no longer Running.
    if state.owner == Some(cpu) {
        state.owner = None;
    }
    let current = state.current;
    let thread = &mut state.threads[current];
    thread.frame = *frame;
    // SAFETY: the thread's FXSAVE area is 512 bytes, 16-byte aligned, and
    // CR0.EM/CR0.TS are clear after boot.
    unsafe { crate::arch::fpu::fxsave(thread.fpu.as_mut_ptr()) };
    if thread.state == ThreadState::Running {
        thread.state = ThreadState::Ready;
    }
}

/// Wake every blocked thread whose absolute deadline passed. Returns true when
/// at least one thread became Ready.
pub fn wake_expired(processes: &mut [Process], now: u64) -> bool {
    let mut woke = false;
    for p in processes.iter_mut() {
        for thread in &mut p.state.threads {
            if let ThreadState::Blocked = thread.state {
                if let Some(wait) = thread.wait {
                    if let Some(deadline) = wait.deadline {
                        if deadline <= now {
                            thread.state = ThreadState::Ready;
                            thread.pending_status = Some(wait.resume_status);
                            thread.wait = None;
                            woke = true;
                        }
                    }
                }
            }
        }
    }
    woke
}

/// Next ready thread for a timer rotation, in global round-robin order
/// starting after the thread currently running in process `current_idx`.
///
/// Highest priority wins; equal priorities rotate. A thread with lower
/// priority than the running one is never selected, matching strict Windows
/// priority semantics (a lower-priority thread cannot preempt a higher one).
fn next_ready_global(processes: &[Process], current_idx: usize) -> Option<(usize, usize)> {
    let count = processes.len();
    let current_thread = processes[current_idx].state.current;
    let current_priority = processes[current_idx]
        .state
        .threads
        .get(current_thread)
        .map_or(0, |thread| thread.priority);
    let mut best: Option<(usize, usize, i32)> = None;
    for process_offset in 0..count {
        let pi = (current_idx + process_offset) % count;
        // Skip processes another CPU is running; this CPU's own process stays
        // eligible for its other threads.
        if pi != current_idx && processes[pi].state.owner.is_some() {
            continue;
        }
        let state = &processes[pi].state;
        let threads = state.threads.len();
        if threads == 0 {
            continue;
        }
        let start = if process_offset == 0 {
            (current_thread + 1) % threads
        } else {
            (state.current + 1) % threads
        };
        for ti in (0..threads).map(|offset| (start + offset) % threads) {
            if pi == current_idx && ti == current_thread {
                continue;
            }
            let thread = &state.threads[ti];
            if !thread.is_ready() {
                continue;
            }
            if best.is_none_or(|(_, _, priority)| thread.priority > priority) {
                best = Some((pi, ti, thread.priority));
            }
        }
    }
    match best {
        Some((pi, ti, priority)) if priority >= current_priority => Some((pi, ti)),
        _ => None,
    }
}

/// How the return path restores the GS base protocol.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReturnPath {
    /// Return through `swapgs; sysretq`: keep GS on the per-CPU area and put
    /// the thread's TEB in KERNEL_GS_BASE.
    Syscall,
    /// Return through `iretq` (no `swapgs`): install the TEB in GS directly;
    /// KERNEL_GS_BASE already holds the per-CPU area.
    Interrupt,
}

/// Timer-rotation scheduling point: switch to the next ready thread in global
/// round-robin order. Unlike [`schedule`], it never blocks or ends the run:
/// when nothing else is ready the interrupted thread simply continues and its
/// context (including the GS base protocol) is left untouched.
///
/// Returns the new PML4 root when the process changed.
pub fn rotate(
    processes: &mut [Process],
    current_idx: &mut usize,
    frame: &mut SyscallFrame,
    cpu: usize,
) -> Option<u64> {
    let (pi, ti) = next_ready_global(processes, *current_idx)?;
    let previous = (*current_idx, processes[*current_idx].state.current);
    save_current(processes, *current_idx, frame, cpu);
    let is_switch = (pi, ti) != previous;
    if is_switch {
        SCHEDULER_STATS[cpu].preemptions.fetch_add(1, Ordering::Relaxed);
        SCHEDULER_STATS[cpu].context_switches.fetch_add(1, Ordering::Relaxed);
    }
    if is_switch && crate::perf::trace::is_enabled() {
        crate::perf::trace::record(crate::perf::trace::TraceKind::SchedulerPreempt, cpu, 0, 0);
        crate::perf::trace::record(crate::perf::trace::TraceKind::SchedulerContextSwitch, cpu, ti as u64, 0);
    }
    if pi == *current_idx {
        load_thread(
            &mut processes[pi].state,
            ti,
            frame,
            ReturnPath::Interrupt,
            cpu,
        );
        None
    } else {
        *current_idx = pi;
        let state = &mut processes[pi].state;
        let root = state.space.root;
        load_thread(state, ti, frame, ReturnPath::Interrupt, cpu);
        Some(root)
    }
}

/// Load a thread's saved context into `frame` and prepare user GS for the
/// given return path.
fn load_thread(
    state: &mut ProcessState,
    index: usize,
    frame: &mut SyscallFrame,
    path: ReturnPath,
    cpu: usize,
) {
    state.owner = Some(cpu);
    SCHEDULER_STATS[cpu].dispatches.fetch_add(1, Ordering::Relaxed);
    if crate::perf::trace::is_enabled() {
        crate::perf::trace::record(
            crate::perf::trace::TraceKind::SchedulerDispatch,
            cpu,
            index as u64,
            0,
        );
    }
    let thread = &mut state.threads[index];
    thread.state = ThreadState::Running;
    thread.last_run = ticks();
    thread.wait = None;
    state.current = index;
    *frame = thread.frame;
    // Apply a status queued by a wakeup that raced with the frame save.
    if let Some(status) = thread.pending_status.take() {
        frame.rax = status as u32 as u64;
    }
    // SAFETY: the thread's FXSAVE area holds a valid image (default control
    // words or a previous FXSAVE), and CR0.EM/CR0.TS are clear after boot.
    unsafe { crate::arch::fpu::fxrstor(thread.fpu.as_mut_ptr()) };
    match path {
        ReturnPath::Syscall => set_next_user_gs(thread.teb),
        ReturnPath::Interrupt => crate::arch::syscall::set_irq_return_state(cpu, thread.teb),
    }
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
/// work). Waking paths (`sched::wake::wake_waiters`, deadline wakes) set
/// the resumed thread's status in its saved frame; `schedule` overwrites
/// the saved frame with the live one, so no status write is needed here.
pub fn block(state: &mut ProcessState, wait: WaitObject) {
    let current = state.current;
    state.threads[current].state = ThreadState::Blocked;
    state.threads[current].wait = Some(wait);
}
