// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Thread and process search utilities for the scheduler.

use crate::syscalls::{Process, ProcessState};

/// Highest-priority ready thread of one process (first index wins ties).
pub(crate) fn best_ready_thread(state: &ProcessState) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (index, thread) in state.threads.iter().enumerate() {
        if !thread.is_ready() {
            continue;
        }
        if best.is_some_and(|b| state.threads[b].priority >= thread.priority) {
            continue;
        }
        best = Some(index);
    }
    best
}

/// Find any ready process and thread, preferring round-robin from `start`.
pub(crate) fn find_any_ready_from(processes: &[Process], start: usize) -> Option<(usize, usize)> {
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
        // Pick highest priority; on tie keep earlier in round-robin scan.
        if best.is_some_and(|(_, _, best_priority)| priority <= best_priority) {
            continue;
        }
        best = Some((pi, ti, priority));
    }
    best.map(|(pi, ti, _)| (pi, ti))
}

/// Next ready thread for a timer rotation, in global round-robin order.
pub(crate) fn next_ready_global(processes: &[Process], current_idx: usize) -> Option<(usize, usize)> {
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