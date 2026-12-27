// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Timer-driven preemption of ring-3 threads.
//!
//! IRQ0 can arrive while a user thread runs in ring 3. The interrupted context
//! lives in an [`InterruptFrame`] on the kernel IRQ stack and resumes through
//! `iretq`, while the scheduler stores user contexts as [`SyscallFrame`]s.
//! Preemption therefore converts between the two representations around a
//! call to [`crate::sched::schedule`].
//!
//! Only ring-3 interrupts preempt: a kernel-mode interrupt can fire inside
//! syscall dispatch holding the process-table lock, and switching threads
//! there would deadlock or corrupt the in-flight syscall state.

use crate::arch::interrupts::InterruptFrame;
use crate::arch::syscall::SyscallFrame;
use core::sync::atomic::Ordering;

/// Copy the interrupted ring-3 context into the scheduler's frame format.
pub(crate) fn interrupt_to_syscall(frame: &InterruptFrame) -> SyscallFrame {
    SyscallFrame {
        r15: frame.r15,
        r14: frame.r14,
        r13: frame.r13,
        r12: frame.r12,
        r11: frame.r11,
        r10: frame.r10,
        r9: frame.r9,
        r8: frame.r8,
        rbp: frame.rbp,
        rdi: frame.rdi,
        rsi: frame.rsi,
        rdx: frame.rdx,
        rcx: frame.rcx,
        rbx: frame.rbx,
        rax: frame.rax,
        rip: frame.rip,
        rflags: frame.rflags,
        user_rsp: frame.rsp,
    }
}

/// Load a scheduled context back into the interrupt frame. `iretq` consumes
/// RIP/RFLAGS/RSP from it; CS, SS, vector and error code stay untouched.
fn syscall_to_interrupt(frame: &mut InterruptFrame, user: &SyscallFrame) {
    frame.r15 = user.r15;
    frame.r14 = user.r14;
    frame.r13 = user.r13;
    frame.r12 = user.r12;
    frame.r11 = user.r11;
    frame.r10 = user.r10;
    frame.r9 = user.r9;
    frame.r8 = user.r8;
    frame.rbp = user.rbp;
    frame.rdi = user.rdi;
    frame.rsi = user.rsi;
    frame.rdx = user.rdx;
    frame.rcx = user.rcx;
    frame.rbx = user.rbx;
    frame.rax = user.rax;
    frame.rip = user.rip;
    frame.rflags = user.rflags;
    frame.rsp = user.user_rsp;
}

/// Every IRQ0 tick on the bootstrap processor: rotate its ring-3 thread when the
/// quantum expired, then decide which application processors need a
/// reschedule IPI. Called with interrupts disabled.
///
/// The 8259 delivers IRQ0 to the BSP only, so this path always runs on CPU 0;
/// it is the system's single timekeeper for AP preemption.
pub fn timer_preempt(frame: &mut InterruptFrame) {
    // Record watchdog state on each tick
    crate::sched::record_watchdog_tick();

    // Ring-0 interrupts (a syscall in progress) are never preempted: the
    // kernel may hold scheduler locks or be mid-syscall. Still wake expired
    // timed waits so sleepers unblock even when the BSP was idle (ring 0).
    if let Some(mut processes) = super::PROCESSES.try_lock() {
        if frame.cs & 3 == 3 {
            rotate_locked(&mut processes, frame, 0);
        } else {
            crate::sched::wake_expired(&mut processes, crate::sched::ticks());
        }
    }
    reschedule_tick();
}

/// Wake the application processors for this tick. They have no timer, and the
/// broadcast also keeps a halted kernel wait loop alive, so every AP is poked.
fn reschedule_tick() {
    if crate::arch::smp::online_cpus() > 1 {
        crate::arch::smp::broadcast_reschedule();
    }
}

/// Rotate the interrupted ring-3 thread of `cpu` after an IPI.
pub fn rotate_interrupted(cpu: usize, frame: &mut InterruptFrame) {
    let Some(mut processes) = super::PROCESSES.try_lock() else {
        return;
    };
    rotate_locked(&mut processes, frame, cpu);
}

/// Shared body of the timer/IPI preemption: wake expired deadlines, rotate if
/// the quantum is over, and rewrite the interrupt frame for the next thread.
fn rotate_locked(processes: &mut spin::MutexGuard<'_, alloc::vec::Vec<super::Process>>, frame: &mut InterruptFrame, cpu: usize) {
    let mut current_idx = super::CURRENT_PROCESS[cpu].load(Ordering::Relaxed);

    // Deadlines must expire even while a CPU-bound thread occupies the CPU;
    // otherwise a timed wait would only be observed at the next block.
    crate::sched::wake_expired(processes, crate::sched::ticks());
    {
        let state = &processes[current_idx].state;
        if !crate::sched::quantum_expired(state) {
            return;
        }
    }

    let mut user_frame = interrupt_to_syscall(frame);
    let switched = crate::sched::rotate(processes, &mut current_idx, &mut user_frame, cpu);
    if let Some(root) = switched {
        // SAFETY: `root` is the target process's PML4 root and the kernel
        // (including this IRQ stack) is mapped in every address space.
        unsafe { crate::arch::write_cr3(root) };
    }
    syscall_to_interrupt(frame, &user_frame);
    super::CURRENT_PROCESS[cpu].store(current_idx, Ordering::Relaxed);
}

/// Start a ready thread on this idle CPU. Returns when there is nothing to
/// run; otherwise it enters ring 3 and never returns.
pub fn run_ready_thread(cpu: usize) {
    let Some(mut processes) = super::PROCESSES.try_lock() else {
        return;
    };
    crate::sched::wake_expired(&mut processes, crate::sched::ticks());
    let Some((pi, ti)) = crate::sched::claim_any_ready(&processes) else {
        return;
    };
    let mut user_frame = processes[pi].state.threads[ti].frame;
    let root = crate::sched::start_thread(&mut processes, pi, ti, &mut user_frame, cpu);
    super::CURRENT_PROCESS[cpu].store(pi, Ordering::Relaxed);
    drop(processes);
    // The scheduler's interrupt return path installed the TEB in GS; the
    // per-CPU area already sits in KERNEL_GS_BASE.
    crate::arch::smp::enter_user_frame(root, &user_frame);
}
