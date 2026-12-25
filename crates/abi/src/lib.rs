//! ABI shared by the Shakilla kernel and its user-mode components.
//!
//! The syscall table is Shakilla's own (documented in docs/architecture.md).
//! It follows the Windows x64 syscall calling convention so that a Windows
//! `ntdll.dll` syscall stub is simply:
//!
//! ```asm
//! mov r10, rcx
//! mov eax, <SSN>
//! syscall
//! ret
//! ```
//!
//! Arguments 1-4 arrive in r10, rdx, r8, r9. Arguments 5+ are on the user
//! stack starting at [rsp + 0x28] (return address + 32-byte shadow space).

#![no_std]

// ---------------------------------------------------------------------------
// Syscall numbers (SSN)
// ---------------------------------------------------------------------------
pub const SSN_NT_TERMINATE_PROCESS: u32 = 0x00;
pub const SSN_NT_WRITE_FILE: u32 = 0x01;
pub const SSN_NT_READ_FILE: u32 = 0x02;
pub const SSN_NT_CLOSE: u32 = 0x03;
pub const SSN_NT_ALLOCATE_VIRTUAL_MEMORY: u32 = 0x04;
pub const SSN_NT_FREE_VIRTUAL_MEMORY: u32 = 0x05;
pub const SSN_NT_DELAY_EXECUTION: u32 = 0x06;
pub const SSN_NT_QUERY_PERFORMANCE_COUNTER: u32 = 0x07;
pub const SSN_NT_CREATE_THREAD: u32 = 0x08;
pub const SSN_NT_EXIT_THREAD: u32 = 0x09;
pub const SSN_NT_WAIT_FOR_SINGLE_OBJECT: u32 = 0x0A;
pub const SSN_NT_CREATE_FILE: u32 = 0x0B;
pub const SSN_NT_QUERY_INFORMATION_FILE: u32 = 0x0C;
pub const SSN_NT_YIELD_EXECUTION: u32 = 0x0D;
pub const SSN_NT_TLS: u32 = 0x0E;
pub const SSN_NT_CREATE_EVENT: u32 = 0x0F;
pub const SSN_NT_SET_EVENT: u32 = 0x10;
pub const SSN_NT_RESET_EVENT: u32 = 0x11;
pub const SSN_NT_RESUME_THREAD: u32 = 0x12;
pub const SSN_NT_WAIT_FOR_MULTIPLE_OBJECTS: u32 = 0x13;
pub const SSN_NT_ADD_VECTORED_EXCEPTION_HANDLER: u32 = 0x14;
pub const SSN_NT_REMOVE_VECTORED_EXCEPTION_HANDLER: u32 = 0x15;
pub const SSN_NT_EXCEPTION_COMPLETE: u32 = 0x16;
pub const SSN_NT_CREATE_PROCESS: u32 = 0x17;
pub const SSN_NT_TERMINATE_PROCESS_EX: u32 = 0x18;
pub const SSN_NT_QUERY_DIRECTORY_FILE: u32 = 0x19;
pub const SSN_NT_CREATE_KEY: u32 = 0x1A;
pub const SSN_NT_SET_VALUE_KEY: u32 = 0x1B;
pub const SSN_NT_QUERY_VALUE_KEY: u32 = 0x1C;
// 0x1D stays reserved for the documented `NtSetInformationFile` contract.
pub const SSN_NT_SET_THREAD_PRIORITY: u32 = 0x1E;

/// Socket API syscall numbers (Phase 5 - Higher-layer socket integration)
pub const SSN_NT_CREATE_SOCKET: u32 = 0x1F;
pub const SSN_NT_BIND_SOCKET: u32 = 0x20;
pub const SSN_NT_LISTEN_SOCKET: u32 = 0x21;
pub const SSN_NT_CONNECT_SOCKET: u32 = 0x22;
pub const SSN_NT_SEND: u32 = 0x23;
pub const SSN_NT_RECEIVE: u32 = 0x24;
pub const SSN_NT_CLOSE_SOCKET: u32 = 0x25;

// ---------------------------------------------------------------------------
// Process creation flags
// ---------------------------------------------------------------------------
pub const CREATE_PROCESS_SUSPENDED: u32 = 0x0000_0004;

// ---------------------------------------------------------------------------
// Thread priorities (Win32 THREAD_PRIORITY_* values)
// ---------------------------------------------------------------------------
pub const THREAD_PRIORITY_IDLE: i32 = -15;
pub const THREAD_PRIORITY_LOWEST: i32 = -2;
pub const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
pub const THREAD_PRIORITY_NORMAL: i32 = 0;
pub const THREAD_PRIORITY_ABOVE_NORMAL: i32 = 1;
pub const THREAD_PRIORITY_HIGHEST: i32 = 2;
pub const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;
/// Base priority of a thread in the normal priority class (0..=31 space).
pub const NORMAL_BASE_PRIORITY: i32 = 8;

// ---------------------------------------------------------------------------
// File creation dispositions
// ---------------------------------------------------------------------------
pub const CREATE_NEW: u32 = 1;
pub const CREATE_ALWAYS: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
pub const OPEN_ALWAYS: u32 = 4;
pub const TRUNCATE_EXISTING: u32 = 5;

// ---------------------------------------------------------------------------
// File information classes
// ---------------------------------------------------------------------------
pub const FILE_NAMES_INFORMATION: u32 = 9;

// ---------------------------------------------------------------------------
// NTSTATUS values (i32; error statuses have the high bit set)
// ---------------------------------------------------------------------------
pub const STATUS_SUCCESS: i32 = 0x0000_0000;
pub const STATUS_TIMEOUT: i32 = 0x0000_0102;
pub const STATUS_NOT_IMPLEMENTED: i32 = 0xC000_0002u32 as i32;
pub const STATUS_INVALID_INFO_CLASS: i32 = 0xC000_0003u32 as i32;
pub const STATUS_ACCESS_VIOLATION: i32 = 0xC000_0005u32 as i32;
pub const STATUS_INVALID_HANDLE: i32 = 0xC000_0008u32 as i32;
pub const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
pub const STATUS_NO_MEMORY: i32 = 0xC000_0017u32 as i32;
pub const STATUS_CONFLICTING_ADDRESSES: i32 = 0xC000_0018u32 as i32;
pub const STATUS_ACCESS_DENIED: i32 = 0xC000_0022u32 as i32;
pub const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
pub const STATUS_NOT_SUPPORTED: i32 = 0xC000_00BBu32 as i32;
pub const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
/// Returned by `NtCreateFile` with `CREATE_NEW` when the file already exists.
pub const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035u32 as i32;
pub const STATUS_END_OF_FILE: i32 = 0xC000_0011u32 as i32;
pub const STATUS_UNSUCCESSFUL: i32 = 0xC000_0001u32 as i32;
pub const STATUS_DISK_FULL: i32 = 0xC000_007Eu32 as i32;
pub const STATUS_IO_ERROR: i32 = 0xC000_001Bu32 as i32;

// ---------------------------------------------------------------------------
// Exception disposition values (returned by exception handlers)
// ---------------------------------------------------------------------------
pub const EXCEPTION_CONTINUE_EXECUTION: i32 = 0x0000_0000;
pub const EXCEPTION_CONTINUE_SEARCH: i32 = 0x0000_0001;
pub const EXCEPTION_EXECUTE_HANDLER: i32 = 0x0000_0002;

// ---------------------------------------------------------------------------
// Exception codes
// ---------------------------------------------------------------------------
pub const STATUS_ILLEGAL_INSTRUCTION: i32 = 0xC000_001Du32 as i32;
pub const STATUS_STACK_OVERFLOW: i32 = 0xC000_00FDu32 as i32;

// ---------------------------------------------------------------------------
// Handles
// ---------------------------------------------------------------------------
/// `GetStdHandle(STD_INPUT_HANDLE)` returns this.
pub const HANDLE_STDIN: usize = 0x100;
/// `GetStdHandle(STD_OUTPUT_HANDLE)` returns this.
pub const HANDLE_STDOUT: usize = 0x101;
/// `GetStdHandle(STD_ERROR_HANDLE)` returns this.
pub const HANDLE_STDERR: usize = 0x102;
/// `INVALID_HANDLE_VALUE`
pub const INVALID_HANDLE_VALUE: usize = usize::MAX;
/// Pseudo handle for the current process (`NtCurrentProcess()`).
pub const CURRENT_PROCESS: usize = usize::MAX;
/// Pseudo handle for the current thread (`NtCurrentThread()`).
pub const CURRENT_THREAD: usize = usize::MAX - 1;

/// `GetStdHandle` input constants.
pub const STD_INPUT_HANDLE: u32 = -10i32 as u32;
pub const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
pub const STD_ERROR_HANDLE: u32 = -12i32 as u32;

/// `ERROR_SUCCESS`, the value returned by `GetLastError` on success.
pub const ERROR_SUCCESS: u32 = 0;

// ---------------------------------------------------------------------------
// Structures shared across the syscall boundary
// ---------------------------------------------------------------------------
/// `IO_STATUS_BLOCK` (x64: union of Status/Pointer is 8 bytes, then Information).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct IoStatusBlock {
    pub status: i32,
    pub _pad: u32,
    pub information: usize,
}

impl IoStatusBlock {
    pub const fn new() -> Self {
        Self {
            status: 0,
            _pad: 0,
            information: 0,
        }
    }
}

/// NT `UNICODE_STRING` header (x64 layout is 16 bytes: Length, MaximumLength, pad, Buffer).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UnicodeString {
    pub length: u16,
    pub maximum_length: u16,
    pub _pad: u32,
    pub buffer: *mut u16,
}

/// `OBJECT_ATTRIBUTES` (x64 layout used by `NtCreateFile`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ObjectAttributes {
    pub length: u32,
    pub _pad: u32,
    pub root_directory: usize,
    pub object_name: *const UnicodeString,
    pub attributes: u32,
    pub _pad2: u32,
    pub security_descriptor: usize,
    pub security_quality_of_service: usize,
}

impl ObjectAttributes {
    pub const fn new() -> Self {
        Self {
            length: core::mem::size_of::<Self>() as u32,
            _pad: 0,
            root_directory: 0,
            object_name: core::ptr::null(),
            attributes: 0,
            _pad2: 0,
            security_descriptor: 0,
            security_quality_of_service: 0,
        }
    }
}

impl Default for ObjectAttributes {
    fn default() -> Self {
        Self::new()
    }
}

/// Windows x64 memory allocation type / protection constants used by
/// `NtAllocateVirtualMemory` and `NtFreeVirtualMemory`.
pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_DECOMMIT: u32 = 0x4000;
pub const MEM_RELEASE: u32 = 0x8000;
pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READONLY: u32 = 0x02;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_EXECUTE: u32 = 0x10;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;

// ---------------------------------------------------------------------------
// Files, threads and wait constants
// ---------------------------------------------------------------------------
pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const FILE_SHARE_READ: u32 = 0x0000_0001;
pub const FILE_SHARE_WRITE: u32 = 0x0000_0002;
pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
pub const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;
pub const WAIT_OBJECT_0: u32 = 0;
pub const WAIT_TIMEOUT: u32 = 258;
pub const WAIT_FAILED: u32 = 0xFFFFFFFF;
pub const INFINITE: u32 = 0xFFFF_FFFF;
pub const FILE_STANDARD_INFORMATION: u32 = 5;
pub const FILE_POSITION_INFORMATION: u32 = 4;

/// Operations for the `NtTls` syscall.
pub const TLS_ALLOC: u32 = 0;
pub const TLS_FREE: u32 = 1;
pub const TLS_SET_VALUE: u32 = 2;
pub const TLS_GET_VALUE: u32 = 3;

/// Event types for `NtCreateEvent`.
pub const SYNCHRONIZATION_EVENT: u32 = 0;
pub const SYNCHRONIZATION_NOTIFICATION_EVENT: u32 = 1;

// ---------------------------------------------------------------------------
// TLS callback reason codes (passed in RDX)
// ---------------------------------------------------------------------------
pub const DLL_PROCESS_ATTACH: u32 = 1;
pub const DLL_THREAD_ATTACH: u32 = 2;
pub const DLL_THREAD_DETACH: u32 = 3;
pub const DLL_PROCESS_DETACH: u32 = 0;
