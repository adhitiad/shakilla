//! Shakilla `kernel32.dll` (milestone 0 subset)
//!
//! Thin Win32 wrappers on top of the `ntdll.dll` native-call layer. All
//! functions use the Windows x64 ABI (`extern "system"`) and are exported by
//! name, so genuine PE executables built by MSVC/MinGW/clang can import them.

#![no_std]

pub mod events;
pub mod files;
pub mod sockets;
pub mod threads;
pub mod tls;

use core::arch::{asm, naked_asm};
use shakilla_abi::*;

// `cargo test` links the test harness against `std`, which already defines
// the panic handler; only the shipped no_std DLL provides its own.
#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtTerminateProcess(process_handle: usize, exit_status: u32) -> i32;
    fn NtTerminateProcessEx(process_handle: usize, exit_status: u32) -> i32;
    fn NtWriteFile(
        file_handle: usize,
        event: usize,
        apc_routine: usize,
        apc_context: usize,
        io_status_block: *mut IoStatusBlock,
        buffer: *const u8,
        length: u32,
        byte_offset: *mut i64,
        key: *mut u32,
    ) -> i32;
    fn NtAllocateVirtualMemory(
        process_handle: usize,
        base_address: *mut usize,
        zero_bits: usize,
        region_size: *mut usize,
        allocation_type: u32,
        protect: u32,
    ) -> i32;
    fn NtFreeVirtualMemory(
        process_handle: usize,
        base_address: *mut usize,
        region_size: *mut usize,
        free_type: u32,
    ) -> i32;
    fn NtQueryPerformanceCounter(counter: *mut i64, frequency: *mut i64) -> i32;
    fn NtDelayExecution(alertable: i32, delay: *const i64) -> i32;
}

/// TEB.LastErrorValue lives at gs:[0x68] on x64 Windows.
const TEB_LAST_ERROR: usize = 0x68;

#[inline]
pub(crate) unsafe fn set_last_error_raw(value: u32) {
    asm!(
        "mov dword ptr gs:[{off}], {val:e}",
        off = const TEB_LAST_ERROR,
        val = in(reg) value,
        options(nostack, preserves_flags),
    );
}

#[inline]
unsafe fn get_last_error_raw() -> u32 {
    let value: u32;
    asm!(
        "mov {val:e}, dword ptr gs:[{off}]",
        off = const TEB_LAST_ERROR,
        val = out(reg) value,
        options(nostack, preserves_flags, readonly),
    );
    value
}

/// Best-effort translation of an NTSTATUS into a Win32 error code.
pub(crate) fn ntstatus_to_win32(status: i32) -> u32 {
    match status {
        STATUS_SUCCESS => ERROR_SUCCESS,
        STATUS_INVALID_HANDLE => 6,        // ERROR_INVALID_HANDLE
        STATUS_INVALID_PARAMETER => 87,    // ERROR_INVALID_PARAMETER
        STATUS_ACCESS_DENIED => 5,         // ERROR_ACCESS_DENIED
        STATUS_NOT_IMPLEMENTED | STATUS_NOT_SUPPORTED => 50, // ERROR_NOT_SUPPORTED
        STATUS_NO_MEMORY => 8,             // ERROR_NOT_ENOUGH_MEMORY
        STATUS_BUFFER_TOO_SMALL => 122,    // ERROR_INSUFFICIENT_BUFFER
        STATUS_ACCESS_VIOLATION => 998,    // ERROR_NOACCESS
        STATUS_CONFLICTING_ADDRESSES => 487, // ERROR_INVALID_ADDRESS
        _ => 317,                          // ERROR_MR_MID_NOT_FOUND
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetLastError() -> u32 {
    get_last_error_raw()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn SetLastError(err: u32) {
    set_last_error_raw(err);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetStdHandle(n_std_handle: u32) -> usize {
    match n_std_handle {
        STD_INPUT_HANDLE => HANDLE_STDIN,
        STD_OUTPUT_HANDLE => HANDLE_STDOUT,
        STD_ERROR_HANDLE => HANDLE_STDERR,
        _ => {
            set_last_error_raw(6);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL WriteFile(HANDLE, LPCVOID, DWORD, LPDWORD, LPOVERLAPPED)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteFile(
    file: usize,
    buffer: *const u8,
    bytes_to_write: u32,
    bytes_written: *mut u32,
    _overlapped: *mut core::ffi::c_void,
) -> i32 {
    let mut iosb = IoStatusBlock::new();
    let status = NtWriteFile(
        file,
        0,
        0,
        0,
        &mut iosb,
        buffer,
        bytes_to_write,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    );
    if !bytes_written.is_null() {
        *bytes_written = iosb.information as u32;
    }
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL WriteConsoleA(HANDLE, LPCVOID, DWORD, LPDWORD, LPVOID)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn WriteConsoleA(
    console: usize,
    buffer: *const u8,
    chars_to_write: u32,
    chars_written: *mut u32,
    _reserved: *mut core::ffi::c_void,
) -> i32 {
    WriteFile(console, buffer, chars_to_write, chars_written, core::ptr::null_mut())
}

/// `VOID ExitProcess(UINT uExitCode)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExitProcess(exit_code: u32) -> ! {
    NtTerminateProcess(CURRENT_PROCESS, exit_code);
    // NtTerminateProcess never returns for the calling process.
    loop {
        core::hint::spin_loop();
    }
}

/// `BOOL TerminateProcess(HANDLE hProcess, UINT uExitCode)`
///
/// The `CURRENT_PROCESS` pseudo handle terminates the caller directly;
/// any other value is resolved as a real process handle in the caller's own
/// handle table through `NtTerminateProcessEx` (TASK-06). Invalid handles and
/// non-process handles (thread, event, file, registry) fail with
/// `ERROR_INVALID_HANDLE` (6).
#[unsafe(no_mangle)]
pub unsafe extern "system" fn TerminateProcess(process: usize, exit_code: u32) -> i32 {
    if process == CURRENT_PROCESS {
        NtTerminateProcess(CURRENT_PROCESS, exit_code);
        // NtTerminateProcess never returns to the calling thread.
        loop {
            core::hint::spin_loop();
        }
    }
    let status = NtTerminateProcessEx(process, exit_code);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `VOID Sleep(DWORD dwMilliseconds)`
///
/// Blocks the calling thread through `NtDelayExecution`; another ready thread
/// runs while this thread waits.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Sleep(milliseconds: u32) {
    if milliseconds == 0 {
        return;
    }
    let interval = (milliseconds as i64).wrapping_mul(10_000).wrapping_neg();
    NtDelayExecution(0, &interval);
}

/// `DWORD GetCurrentProcessId()`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentProcessId() -> u32 {
    // TEB.ClientId.UniqueProcess lives at gs:[0x40].
    let value: u32;
    asm!(
        "mov {val:e}, dword ptr gs:[0x40]",
        val = out(reg) value,
        options(nostack, preserves_flags, readonly),
    );
    value
}

/// `DWORD GetCurrentThreadId()`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentThreadId() -> u32 {
    // TEB.ClientId.UniqueThread lives at gs:[0x48].
    let value: u32;
    asm!(
        "mov {val:e}, dword ptr gs:[0x48]",
        val = out(reg) value,
        options(nostack, preserves_flags, readonly),
    );
    value
}

/// `HANDLE GetCurrentProcess()` -> pseudo handle (-1)
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentProcess() -> usize {
    CURRENT_PROCESS
}

/// `HANDLE GetCurrentThread()` -> pseudo handle (-2)
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCurrentThread() -> usize {
    CURRENT_THREAD
}

/// `LPWSTR GetCommandLineW()` returns the CommandLine.Buffer from the PEB
/// process parameters. Implemented in assembly because it needs GS-relative
/// access without a Rust stack frame assumption.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetCommandLineW() {
    naked_asm!(
        // rax = gs:[0x60] (PEB)
        // rax = [rax + 0x20] (ProcessParameters)
        // rax = [rax + 0x70] (CommandLine UNICODE_STRING header)
        // rax = [rax + 0x78] (CommandLine.Buffer; UNICODE_STRING.Buffer = +0x08)
        "mov rax, qword ptr gs:[0x60]",
        "mov rax, qword ptr [rax + 0x20]",
        "mov rax, qword ptr [rax + 0x78]",
        "ret",
    )
}

/// `LPVOID VirtualAlloc(LPVOID lpAddress, SIZE_T dwSize, DWORD flAllocationType, DWORD flProtect)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VirtualAlloc(
    address: usize,
    size: usize,
    allocation_type: u32,
    protect: u32,
) -> usize {
    let mut base = address;
    let mut region_size = size;
    let status = NtAllocateVirtualMemory(
        CURRENT_PROCESS,
        &mut base,
        0,
        &mut region_size,
        allocation_type,
        protect,
    );
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        base
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL VirtualFree(LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VirtualFree(
    address: usize,
    size: usize,
    free_type: u32,
) -> i32 {
    let mut base = address;
    let mut region_size = size;
    let status = NtFreeVirtualMemory(CURRENT_PROCESS, &mut base, &mut region_size, free_type);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL QueryPerformanceCounter(LARGE_INTEGER *lpPerformanceCount)`
#[unsafe(no_mangle)]
pub unsafe extern "system" fn QueryPerformanceCounter(counter: *mut i64) -> i32 {
    let mut frequency = 0i64;
    let status = NtQueryPerformanceCounter(counter, &mut frequency);
    if status >= 0 {
        set_last_error_raw(ERROR_SUCCESS);
        1
    } else {
        set_last_error_raw(ntstatus_to_win32(status));
        0
    }
}

/// `BOOL GetExitCodeProcess(HANDLE hProcess, LPDWORD lpExitCode)`
///
/// Milestone 0 stub: reports STILL_ACTIVE for any valid handle. Real process
/// exit-code tracking is deferred to a later milestone.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetExitCodeProcess(_process: usize, exit_code: *mut u32) -> i32 {
    if exit_code.is_null() {
        set_last_error_raw(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    *exit_code = 259; // STILL_ACTIVE
    set_last_error_raw(0); // ERROR_SUCCESS
    1
}
