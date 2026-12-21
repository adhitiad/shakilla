//! TLS Win32 APIs: `TlsAlloc`, `TlsFree`, `TlsSetValue`, `TlsGetValue`.

use shakilla_abi::*;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub(crate) fn NtTls(operation: u32, slot: usize, argument: usize) -> i32;
}

use super::{set_last_error_raw, ERROR_SUCCESS};
use super::ntstatus_to_win32;

/// `DWORD TlsAlloc(void)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TlsAlloc() -> u32 {
    let mut slot = 0usize;
    let status = NtTls(TLS_ALLOC, 0, &mut slot as *mut usize as usize);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        slot as u32
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0xFFFFFFFF
    }
}

/// `BOOL TlsFree(DWORD)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TlsFree(slot: u32) -> i32 {
    let status = NtTls(TLS_FREE, slot as usize, 0);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL TlsSetValue(DWORD, LPVOID)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TlsSetValue(slot: u32, value: usize) -> i32 {
    let status = NtTls(TLS_SET_VALUE, slot as usize, value);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `LPVOID TlsGetValue(DWORD)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TlsGetValue(slot: u32) -> usize {
    let mut value = 0usize;
    let status = NtTls(TLS_GET_VALUE, slot as usize, &mut value as *mut usize as usize);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        value
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}
