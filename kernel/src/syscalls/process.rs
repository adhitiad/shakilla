//! Process termination syscalls.

use super::{Outcome, Process};
use crate::arch::syscall::SyscallFrame;
use crate::sched::thread::ThreadState;
use shakilla_abi::*;

/// End the whole run. Status 0 prints `USER_EXIT_OK` and asks QEMU for exit
/// code 33; any other status prints `USER_EXIT_FAILURE` and asks for 35.
pub fn exit_process(exit_status: u32) -> ! {
    // Per-CPU scheduler counters give the boot log evidence of how much
    // scheduling each CPU performed (including timer preemptions).
    for cpu in 0..crate::arch::smp::online_cpus() {
        let stats = crate::sched::stats(cpu);
        crate::kprintln!(
            "[sched] cpu{} dispatches={} preemptions={}",
            cpu,
            stats.dispatches.load(core::sync::atomic::Ordering::Relaxed),
            stats.preemptions.load(core::sync::atomic::Ordering::Relaxed)
        );
    }
    crate::memory::print_snapshot("exit");
    if exit_status == 0 {
        crate::kprintln!("USER_EXIT_OK");
        crate::qemu::exit_qemu(crate::qemu::QEMU_EXIT_SUCCESS);
    }
    crate::kprintln!("USER_EXIT_FAILURE exit={:#x}", exit_status);
    crate::qemu::exit_qemu(crate::qemu::QEMU_EXIT_FAILURE);
}

/// `NtTerminateProcess(ProcessHandle, ExitStatus)`
///
/// Only the current-process pseudo handle is supported. Terminating the
/// current process ends *that process*, not the run (K3): every thread of
/// the process is marked Exited, cross-process waiters on its handle are
/// woken, the scheduler switches to another runnable process when one
/// exists, and the run ends with `exit_status` only when no runnable
/// process remains.
pub fn terminate_process(
    processes: &mut [Process],
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let process = frame.r10;
    let exit_status = frame.rdx as u32;
    if process != CURRENT_PROCESS as u64 {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    terminate_current_process(processes, current_idx, exit_status)
}

/// Terminate the current process: mark every thread Exited, record the exit
/// status, wake every waiter (system-wide, including multi-object waits that
/// include this process's handle), then switch to another runnable process or
/// end the run with `status`. Shared by `NtTerminateProcess`,
/// `NtTerminateProcessEx` (current target) and last-thread `NtExitThread`.
pub fn terminate_current_process(
    processes: &mut [Process],
    current_idx: usize,
    status: u32,
) -> Outcome {
    {
        let process = &mut processes[current_idx];
        let stats = process.state.vm.stats(&process.state.space);
        crate::memory::print_vm_snapshot("exit", process.pid, stats);
        process.exit_code = status;
        for thread in &mut process.state.threads {
            thread.state = ThreadState::Exited;
            thread.wait = None;
        }
    }
    crate::sched::wake::wake_waiters(processes);
    // A ready thread is runnable now; a blocked thread with a deadline is
    // runnable later and must let the scheduler wait for its timer instead of
    // ending the run early.
    let other_runnable = processes.iter().enumerate().any(|(i, p)| {
        i != current_idx
            && (p.state.owner.is_some()
                || p.state.threads.iter().any(|t| {
                    t.is_ready()
                        || (t.state == ThreadState::Blocked
                            && matches!(t.wait, Some(wait) if wait.deadline.is_some()))
                }))
    });
    if other_runnable {
        Outcome::Scheduled
    } else {
        exit_process(status)
    }
}