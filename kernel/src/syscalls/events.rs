//! Synchronization event syscalls: NtCreateEvent, NtSetEvent, NtResetEvent.
//!
//! Events are process-local kernel objects referenced by handle values from
//! `0x200` upward. `NtWaitForSingleObject` blocks a thread on an event handle;
//! `NtSetEvent` wakes every thread waiting on that handle.

use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;

/// `NtCreateEvent(PHANDLE EventHandle, ULONG ManualReset, ULONG InitialState)`
///
/// Shakilla's simplified event creation syscall. `kernel32!CreateEventA` and
/// `CreateEventW` wrap it with the real Win32 signature.
pub fn create_event(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle_ptr = frame.r10;
    let manual_reset = frame.rdx as u32;
    let initial_state = frame.r8 as u32;
    if let Err(status) = user::check_range(&state.space, handle_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if manual_reset > 1 || initial_state > 1 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    let handle = match ht::allocate(&mut state.handles) {
        Some(handle) => handle,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    state.handles[handle - 0x200] = Some(ht::Handle::Event(ht::EventObject {
        signaled: initial_state != 0,
        manual_reset: manual_reset != 0,
    }));
    match user::write_u64(&state.space, handle_ptr, handle as u64) {
        Ok(()) => Outcome::Status(STATUS_SUCCESS),
        Err(status) => {
            // The caller never received the handle; do not leave a live
            // event object behind it (TASK-05 failure-path consistency).
            ht::remove(&mut state.handles, handle);
            Outcome::Status(status)
        }
    }
}

fn with_event(
    state: &mut ProcessState,
    handle: usize,
    action: impl FnOnce(&mut ht::EventObject),
) -> Outcome {
    match ht::get_mut(&mut state.handles, handle) {
        Some(ht::Handle::Event(event)) => {
            action(event);
            Outcome::Status(STATUS_SUCCESS)
        }
        _ => Outcome::Status(STATUS_INVALID_HANDLE),
    }
}

/// `NtSetEvent(HANDLE Event)` — signal the event and wake its waiters.
pub fn set_event(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    let result = with_event(state, handle, |event| {
        event.signaled = true;
    });
    if matches!(result, Outcome::Status(STATUS_SUCCESS)) {
        crate::sched::wake_handle(state, handle);
    }
    result
}

/// `NtResetEvent(HANDLE Event)` — clear the event state.
pub fn reset_event(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    with_event(state, handle, |event| {
        event.signaled = false;
    })
}
