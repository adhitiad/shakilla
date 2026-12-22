//! Event Win32 APIs: `CreateEventA/W`, `SetEvent`, `ResetEvent`.

use shakilla_abi::*;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub(crate) fn NtCreateEvent(
        event_handle: *mut usize,
        manual_reset: u32,
        initial_state: u32,
    ) -> i32;
    pub(crate) fn NtSetEvent(event: usize) -> i32;
    pub(crate) fn NtResetEvent(event: usize) -> i32;
}

use super::{set_last_error_raw, ERROR_SUCCESS};
use super::ntstatus_to_win32;

unsafe fn create_event(manual_reset: i32, initial_state: i32) -> usize {
    let mut handle = 0usize;
    // Win32 BOOL semantics: any nonzero value is TRUE. Normalize before
    // calling the kernel; NtCreateEvent itself keeps the strict 0/1
    // validation for direct native-API callers.
    let status = NtCreateEvent(
        &mut handle,
        i32::from(manual_reset != 0) as u32,
        i32::from(initial_state != 0) as u32,
    );
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        handle
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `HANDLE CreateEventA(LPSECURITY_ATTRIBUTES, BOOL, BOOL, LPCSTR)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateEventA(
    _security: usize,
    manual_reset: i32,
    initial_state: i32,
    _name: *const i8,
) -> usize {
    create_event(manual_reset, initial_state)
}

/// `HANDLE CreateEventW(LPSECURITY_ATTRIBUTES, BOOL, BOOL, LPCWSTR)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateEventW(
    _security: usize,
    manual_reset: i32,
    initial_state: i32,
    _name: *const u16,
) -> usize {
    create_event(manual_reset, initial_state)
}

/// `BOOL SetEvent(HANDLE)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetEvent(event: usize) -> i32 {
    let status = NtSetEvent(event);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL ResetEvent(HANDLE)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ResetEvent(event: usize) -> i32 {
    let status = NtResetEvent(event);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}
