//! Per-thread TLS slots used by `kernel32!TlsAlloc` and friends.
//!
//! Shakilla's `NtTls` is a small custom syscall rather than a Windows NT API
//! number; `kernel32.dll` exposes the real Win32 `Tls*` signatures on top.

use super::{user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;

/// Maximum number of TLS slots one process can allocate. Every slot grows
/// the TLS vector of every existing thread, so the cap bounds kernel heap
/// growth from a single misbehaving process (TASK-05 resource limit).
const MAX_TLS_SLOTS: usize = 256;

/// `NtTls(Operation, Slot, ValueOrOutPointer)`
pub fn tls(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let operation = frame.r10 as u32;
    let slot = frame.rdx as usize;
    let argument = frame.r8;

    match operation {
        TLS_ALLOC => {
            if state.tls_slots >= MAX_TLS_SLOTS {
                return Outcome::Status(STATUS_NO_MEMORY);
            }
            if let Err(status) = user::check_range(&state.space, argument, 8, true) {
                return Outcome::Status(status);
            }
            let new_slot = state.tls_slots;
            state.tls_slots += 1;
            for thread in state.threads.iter_mut() {
                thread.tls.push(None);
            }
            match user::write_u64(&state.space, argument, new_slot as u64) {
                Ok(()) => Outcome::Status(STATUS_SUCCESS),
                Err(status) => Outcome::Status(status),
            }
        }
        TLS_FREE => {
            if slot >= state.tls_slots {
                return Outcome::Status(STATUS_INVALID_PARAMETER);
            }
            for thread in state.threads.iter_mut() {
                // Threads created after this slot was allocated may carry a
                // shorter vector; only clear slots that exist. Indexing
                // unconditionally would panic the kernel on user input.
                if slot < thread.tls.len() {
                    thread.tls[slot] = None;
                }
            }
            Outcome::Status(STATUS_SUCCESS)
        }
        TLS_SET_VALUE => {
            let current = &mut state.threads[state.current];
            if slot >= current.tls.len() {
                return Outcome::Status(STATUS_INVALID_PARAMETER);
            }
            current.tls[slot] = Some(argument as usize);
            Outcome::Status(STATUS_SUCCESS)
        }
        TLS_GET_VALUE => {
            if let Err(status) = user::check_range(&state.space, argument, 8, true) {
                return Outcome::Status(status);
            }
            let value = state.threads[state.current]
                .tls
                .get(slot)
                .copied()
                .flatten()
                .unwrap_or(0);
            match user::write_u64(&state.space, argument, value as u64) {
                Ok(()) => Outcome::Status(STATUS_SUCCESS),
                Err(status) => Outcome::Status(status),
            }
        }
        _ => Outcome::Status(STATUS_INVALID_PARAMETER),
    }
}
