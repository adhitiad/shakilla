// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Reclamation of exited processes after a syscall (TASK-06).
//!
//! A process that has exited becomes a zombie: its threads are all Exited,
//! but its address space and handle table are released once it is not the
//! current process. The zombie table entry itself is dropped only when no
//! handle (`Handle::Process`/`Handle::Thread`) and no blocked wait target
//! still names its PID. Process and thread handles therefore keep the PID
//! stable until their holder closes them, while handle generations prevent a
//! reopened slot from aliasing an old handle value.

use super::{Process, handles as ht};
use crate::memory::teardown;
use crate::sched::thread::{ThreadState, WaitTarget};
use alloc::vec::Vec;

/// True when any process still holds a handle naming `pid`.
fn has_handle_reference(processes: &[Process], pid: u32) -> bool {
    processes.iter().any(|process| {
        ht::live(&process.state.handles).any(|handle| match handle {
            ht::Handle::Process(target) => *target == pid,
            ht::Handle::Thread { pid: target, .. } => *target == pid,
            _ => false,
        })
    })
}

/// True when any blocked thread waits on `pid` (process, thread or event
/// target). Such a entry must stay until the wait resolves so the target
/// remains observable as a zombie instead of disappearing.
fn has_wait_reference(processes: &[Process], pid: u32) -> bool {
    processes.iter().any(|process| {
        process.state.threads.iter().any(|thread| {
            if thread.state != ThreadState::Blocked {
                return false;
            }
            let Some(wait) = thread.wait.as_ref() else {
                return false;
            };
            wait.targets
                .iter()
                .take(wait.target_count.min(64))
                .any(|target| match target {
                    WaitTarget::Process(target) => *target == pid,
                    WaitTarget::Thread { pid: target, .. } => *target == pid,
                    WaitTarget::Event { pid: target, .. } => *target == pid,
                    WaitTarget::None => false,
                })
        })
    })
}

/// Release resources of exited non-current processes and drop zombie entries
/// that nothing references anymore.
///
/// Called at the end of every syscall after the scheduler selected the next
/// process and its CR3 is loaded, so `destroy_space` never tears down the
/// page table that is currently active.
pub fn finish_syscall(processes: &mut Vec<Process>, current_idx: &mut usize) {
    for (index, process) in processes.iter_mut().enumerate() {
        if index == *current_idx
            || process.state.owner.is_some()
            || !process.has_exited()
            || process.resources_released
        {
            continue;
        }
        let stats = process.state.vm.stats(&process.state.space);
        crate::memory::print_vm_snapshot("reap", process.pid, stats);
        teardown::destroy_space(&process.state.space);
        process.state.vm.clear();
        process.state.modules.clear();
        process.state.handles.clear();
        process.resources_released = true;
    }

    let mut index = 0;
    while index < processes.len() {
        let candidate = &processes[index];
        let is_reapable = index != *current_idx
            && candidate.state.owner.is_none()
            && candidate.has_exited()
            && candidate.resources_released;
        if !is_reapable {
            index += 1;
            continue;
        }
        let pid = candidate.pid;
        if has_handle_reference(processes, pid) || has_wait_reference(processes, pid) {
            index += 1;
            continue;
        }
        processes.remove(index);
        if index < *current_idx {
            *current_idx -= 1;
        }
        // Other CPUs' CURRENT_PROCESS slots name slots above the removed one;
        // shift them down so they don't dispatch against the wrong process.
        super::fixup_process_indices(index);
    }
}
