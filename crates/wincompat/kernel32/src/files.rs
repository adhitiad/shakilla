//! File Win32 APIs: `CreateFileA`, `ReadFile`, `CloseHandle`, `GetFileSizeEx`.

use core::ffi::c_void;
use shakilla_abi::*;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub(crate) fn NtCreateFile(
        file_handle: *mut usize,
        desired_access: u32,
        object_attributes: *const ObjectAttributes,
        io_status_block: *mut IoStatusBlock,
        allocation_size: *mut i64,
        file_attributes: u32,
        share_access: u32,
        create_disposition: u32,
        create_options: u32,
        ea_buffer: *mut c_void,
        ea_length: u32,
    ) -> i32;
    pub(crate) fn NtReadFile(
        file_handle: usize,
        event: usize,
        apc_routine: usize,
        apc_context: usize,
        io_status_block: *mut IoStatusBlock,
        buffer: *mut u8,
        length: u32,
        byte_offset: *mut i64,
        key: *mut u32,
    ) -> i32;
    pub(crate) fn NtClose(handle: usize) -> i32;
    pub(crate) fn NtQueryInformationFile(
        file_handle: usize,
        io_status_block: *mut IoStatusBlock,
        file_information: *mut c_void,
        length: u32,
        class: u32,
    ) -> i32;
}

use super::{set_last_error_raw, ERROR_SUCCESS};
use super::ntstatus_to_win32;

/// Convert an ANSI path to a stack UTF-16 buffer and fill a `UNICODE_STRING`.
/// Returns `None` when the path is empty or too long.
unsafe fn ansi_to_unicode_string(
    path: *const i8,
    buffer: *mut u16,
    capacity_units: usize,
) -> Option<UnicodeString> {
    if path.is_null() || capacity_units == 0 {
        return None;
    }
    let mut units = 0usize;
    while units < capacity_units {
        let byte = *path.add(units);
        if byte == 0 {
            break;
        }
        *buffer.add(units) = byte as u16;
        units += 1;
    }
    if units == capacity_units && *path.add(units) != 0 {
        return None;
    }
    *buffer.add(units) = 0;
    Some(UnicodeString {
        length: (units * 2) as u16,
        maximum_length: (units as u16 + 1) * 2,
        _pad: 0,
        buffer: buffer as *mut u16,
    })
}

/// `HANDLE CreateFileA(LPCSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateFileA(
    file_name: *const i8,
    desired_access: u32,
    share_mode: u32,
    _security_attributes: usize,
    creation_disposition: u32,
    flags_and_attributes: u32,
    _template_file: usize,
) -> usize {
    // The path buffer is fully written by `ansi_to_unicode_string`; avoiding a
    // zeroed array keeps the no-CRT DLL free of a `memset` dependency.
    let mut wide = core::mem::MaybeUninit::<[u16; 260]>::uninit();
    let buffer = wide.as_mut_ptr() as *mut u16;
    let Some(mut name) = ansi_to_unicode_string(file_name, buffer, 260) else {
        set_last_error_raw(123); // ERROR_INVALID_NAME
        return INVALID_HANDLE_VALUE;
    };
    name.buffer = buffer;
    let mut attributes = ObjectAttributes::new();
    attributes.object_name = &name;
    let mut handle = 0usize;
    let mut iosb = IoStatusBlock::new();
    let status = NtCreateFile(
        &mut handle,
        desired_access,
        &attributes,
        &mut iosb,
        core::ptr::null_mut(),
        flags_and_attributes,
        share_mode,
        creation_disposition,
        0,
        core::ptr::null_mut(),
        0,
    );
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        handle
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        INVALID_HANDLE_VALUE
    }
}

/// `BOOL ReadFile(HANDLE, LPVOID, DWORD, LPDWORD, LPOVERLAPPED)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ReadFile(
    file: usize,
    buffer: *mut u8,
    bytes_to_read: u32,
    bytes_read: *mut u32,
    _overlapped: *mut c_void,
) -> i32 {
    let mut iosb = IoStatusBlock::new();
    let status = NtReadFile(
        file,
        0,
        0,
        0,
        &mut iosb,
        buffer,
        bytes_to_read,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    if !bytes_read.is_null() {
        *bytes_read = iosb.information as u32;
    }
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL CloseHandle(HANDLE)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CloseHandle(handle: usize) -> i32 {
    let status = NtClose(handle);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL GetFileSizeEx(HANDLE, PLARGE_INTEGER)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetFileSizeEx(file: usize, size: *mut i64) -> i32 {
    if size.is_null() {
        set_last_error_raw(87);
        return 0;
    }
    #[repr(C)]
    struct StandardInformation {
        allocation_size: i64,
        end_of_file: i64,
        number_of_links: u32,
        delete_pending: u8,
        directory: u8,
    }
    let mut info = StandardInformation {
        allocation_size: 0,
        end_of_file: 0,
        number_of_links: 0,
        delete_pending: 0,
        directory: 0,
    };
    let mut iosb = IoStatusBlock::new();
    let status = NtQueryInformationFile(
        file,
        &mut iosb,
        &mut info as *mut _ as *mut c_void,
        core::mem::size_of::<StandardInformation>() as u32,
        FILE_STANDARD_INFORMATION,
    );
    if status >= 0 {
        *size = info.end_of_file;
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}
