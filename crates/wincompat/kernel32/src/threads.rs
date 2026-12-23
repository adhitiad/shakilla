//! Thread and wait Win32 APIs: `CreateThread`, `ExitThread`,
//! `WaitForSingleObject`, `SwitchToThread`.

use shakilla_abi::*;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub(crate) fn NtCreateThread(
        thread_handle: *mut usize,
        stack_size: u32,
        start_address: usize,
        parameter: usize,
        creation_flags: u32,
        thread_id: *mut u32,
    ) -> i32;
    pub(crate) fn NtExitThread(exit_status: u32) -> i32;
    pub(crate) fn NtWaitForSingleObject(
        handle: usize,
        alertable: u32,
        timeout: *mut i64,
    ) -> i32;
    pub(crate) fn NtYieldExecution() -> i32;
    pub(crate) fn NtResumeThread(thread_handle: usize) -> i32;
    pub(crate) fn NtWaitForMultipleObjects(
        handles: *const usize,
        count: u32,
        wait_all: u32,
        timeout: *mut i64,
    ) -> i32;
    pub(crate) fn NtCreateProcess(
        process_handle: *mut usize,
        image_path: *const u16,
        creation_flags: u32,
        process_id: *mut u32,
        thread_handle: *mut usize,
    ) -> i32;
    pub(crate) fn NtSetThreadPriority(thread_handle: usize, base_priority: i32) -> i32;
}

use super::{set_last_error_raw, ERROR_SUCCESS};
use super::ntstatus_to_win32;

/// Maximum ANSI path length accepted by the UTF-16 path contract (Windows
/// `MAX_PATH` minus the terminating NUL).
const MAX_PATH_CHARS: usize = 259;
/// Win32 Error Code for a filename or path exceeding the path limit.
const ERROR_FILENAME_EXCED_RANGE: u32 = 206;


/// `HANDLE CreateThread(LPSECURITY_ATTRIBUTES, SIZE_T, LPTHREAD_START_ROUTINE,
///                      LPVOID, DWORD, LPDWORD)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateThread(
    _security: usize,
    stack_size: u32,
    start_address: usize,
    parameter: usize,
    creation_flags: u32,
    thread_id: *mut u32,
) -> usize {
    if start_address == 0 {
        set_last_error_raw(87);
        return 0;
    }
    let mut handle = 0usize;
    let mut id = 0u32;
    let status = NtCreateThread(
        &mut handle,
        stack_size,
        start_address,
        parameter,
        creation_flags,
        if thread_id.is_null() {
            core::ptr::null_mut()
        } else {
            &mut id
        },
    );
    if status >= 0 {
        if !thread_id.is_null() {
            *thread_id = id;
        }
        set_last_error_raw(ERROR_SUCCESS);
        handle
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `VOID ExitThread(DWORD)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExitThread(exit_code: u32) -> ! {
    NtExitThread(exit_code);
    loop {
        core::hint::spin_loop();
    }
}

/// `DWORD WaitForSingleObject(HANDLE, DWORD)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WaitForSingleObject(handle: usize, milliseconds: u32) -> u32 {
    // Relative timeout in 100 ns units, negative per the NT convention: the
    // kernel reads a positive interval as absolute PIT ticks (K2). Zero
    // polls (the kernel times out immediately); INFINITE passes NULL.
    let mut timeout = (milliseconds as i64)
        .wrapping_mul(10_000)
        .wrapping_neg();
    let timeout_ptr: *mut i64 = if milliseconds == INFINITE {
        core::ptr::null_mut()
    } else {
        &mut timeout
    };
    let status = NtWaitForSingleObject(handle, 0, timeout_ptr);
    // STATUS_TIMEOUT (0x0000_0102) has success severity, so it must be
    // matched before the `>= 0` arm; otherwise every timed-out wait would
    // be reported as WAIT_OBJECT_0.
    match status {
        STATUS_TIMEOUT => {
            set_last_error_raw(ERROR_SUCCESS);
            WAIT_TIMEOUT
        }
        x if x >= 0 => {
            set_last_error_raw(ERROR_SUCCESS);
            WAIT_OBJECT_0
        }
        other => {
            set_last_error_raw(ntstatus_to_win32(other));
            WAIT_FAILED
        }
    }
}

/// `BOOL SwitchToThread(void)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SwitchToThread() -> i32 {
    let status = NtYieldExecution();
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// Map a Win32 `THREAD_PRIORITY_*` value to a base priority in the 0..=31
/// scheduler space. Shakilla has no process priority classes yet, so the
/// normal class (base 8) is assumed, like Windows' default.
fn base_priority(priority: i32) -> i32 {
    match priority {
        THREAD_PRIORITY_IDLE => 1,
        THREAD_PRIORITY_TIME_CRITICAL => 15,
        THREAD_PRIORITY_LOWEST => 6,
        THREAD_PRIORITY_BELOW_NORMAL => 7,
        THREAD_PRIORITY_NORMAL => NORMAL_BASE_PRIORITY,
        THREAD_PRIORITY_ABOVE_NORMAL => 9,
        THREAD_PRIORITY_HIGHEST => 10,
        // Windows accepts other relative values within the class range.
        other => (NORMAL_BASE_PRIORITY + other).clamp(1, 15),
    }
}

/// `BOOL SetThreadPriority(HANDLE hThread, int nPriority)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetThreadPriority(thread_handle: usize, priority: i32) -> i32 {
    let status = NtSetThreadPriority(thread_handle, base_priority(priority));
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `DWORD ResumeThread(HANDLE hThread)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ResumeThread(thread_handle: usize) -> u32 {
    let status = NtResumeThread(thread_handle);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        status as u32
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0xFFFFFFFF
    }
}

/// `DWORD WaitForMultipleObjects(DWORD nCount, const HANDLE *lpHandles,
///                                BOOL bWaitAll, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WaitForMultipleObjects(
    n_count: u32,
    handles: *const usize,
    wait_all: i32,
    milliseconds: u32,
) -> u32 {
    // Negative relative timeout per the NT convention (K2); see
    // WaitForSingleObject for the full contract.
    let mut timeout = (milliseconds as i64)
        .wrapping_mul(10_000)
        .wrapping_neg();
    let timeout_ptr: *mut i64 = if milliseconds == INFINITE {
        core::ptr::null_mut()
    } else {
        &mut timeout
    };
    let status = NtWaitForMultipleObjects(handles, n_count, wait_all as u32, timeout_ptr);
    // STATUS_TIMEOUT has success severity; match it before the `>= 0` arm
    // (see WaitForSingleObject for the full rationale).
    match status {
        STATUS_TIMEOUT => {
            set_last_error_raw(ERROR_SUCCESS);
            WAIT_TIMEOUT
        }
        x if x >= 0 => {
            set_last_error_raw(ERROR_SUCCESS);
            x as u32
        }
        other => {
            set_last_error_raw(ntstatus_to_win32(other));
            WAIT_FAILED
        }
    }
}

/// `BOOL CreateProcessA(...)`
///
/// Calls `NtCreateProcess` with `CreationFlags` forwarded and `lpApplicationName`
/// converted to UTF-16 when non-NULL (NULL selects the documented default
/// `Apps/child.exe`). Fills `PROCESS_INFORMATION` when provided: `hProcess`
/// and `hThread` both live in the caller's handle table (TASK-06) and are
/// waitable/resumable from the parent.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateProcessA(
    application_name: *const i8,
    _command_line: *mut i8,
    _process_attributes: usize,
    _thread_attributes: usize,
    _inherit_handles: i32,
    creation_flags: u32,
    _environment: usize,
    _current_directory: *const i8,
    _startup_info: usize,
    process_information: usize,
) -> i32 {
    /// Win32 `PROCESS_INFORMATION` layout (24 bytes on x64).
    #[repr(C)]
    struct ProcessInformation {
        h_process: usize,
        h_thread: usize,
        process_id: u32,
        thread_id: u32,
    }

    // Convert the ANSI image path to the UTF-16 contract `NtCreateProcess`
    // expects. Bytes are zero-extended to UTF-16; the initramfs image-path
    // contract accepts ASCII only, so non-ASCII bytes are rejected by the
    // kernel.
    let mut image_buffer = core::mem::MaybeUninit::<[u16; 260]>::uninit();
    let buffer = image_buffer.as_mut_ptr() as *mut u16;
    let image_ptr: *const u16 = if application_name.is_null() {
        core::ptr::null()
    } else {
        let mut length = 0usize;
        while length < MAX_PATH_CHARS {
            let byte = *application_name.add(length) as u8;
            if byte == 0 {
                break;
            }
            *buffer.add(length) = byte as u16;
            length += 1;
        }
        // Reject overlong paths instead of silently truncating them into a
        // different image name.
        if *application_name.add(length) != 0 {
            set_last_error_raw(ERROR_FILENAME_EXCED_RANGE);
            return 0;
        }
        *buffer.add(length) = 0;
        buffer as *const u16
    };

    let mut process_handle = 0usize;
    let mut process_id = 0u32;
    let mut thread_handle = 0usize;
    let status = NtCreateProcess(
        &mut process_handle,
        image_ptr,
        creation_flags,
        &mut process_id,
        &mut thread_handle,
    );
    if status >= 0 {
        if process_information != 0 {
            // SAFETY: the caller passed a valid pointer to a writable
            // 24-byte PROCESS_INFORMATION buffer per the Win32 contract; the
            // fields are plain integers with no provenance requirements.
            let out = process_information as *mut ProcessInformation;
            (*out).h_process = process_handle;
            (*out).h_thread = thread_handle;
            (*out).process_id = process_id;
            (*out).thread_id = 1; // the child's main thread is TID 1
        }
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}
