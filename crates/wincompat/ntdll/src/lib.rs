//! Shakilla `ntdll.dll`
//!
//! The native-call layer of the Windows personality. Every `Nt*` function here
//! is a real Windows x64 syscall stub (`mov r10, rcx; mov eax, SSN; syscall; ret`).
//! Higher-level DLLs such as `kernel32.dll` call into these exports, exactly as
//! on Windows.

#![no_std]

use core::arch::naked_asm;

// `cargo test` links the test harness against `std`, which already defines
// the panic handler; only the shipped no_std DLL provides its own.
#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

macro_rules! syscall_stub {
    ($name:ident, $ssn:expr) => {
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name() {
            naked_asm!(
                "mov r10, rcx",
                "mov eax, {ssn}",
                "syscall",
                "ret",
                ssn = const $ssn,
            )
        }
    };
}

syscall_stub!(NtTerminateProcess, shakilla_abi::SSN_NT_TERMINATE_PROCESS);
syscall_stub!(NtWriteFile, shakilla_abi::SSN_NT_WRITE_FILE);
syscall_stub!(NtReadFile, shakilla_abi::SSN_NT_READ_FILE);
syscall_stub!(NtClose, shakilla_abi::SSN_NT_CLOSE);
syscall_stub!(NtAllocateVirtualMemory, shakilla_abi::SSN_NT_ALLOCATE_VIRTUAL_MEMORY);
syscall_stub!(NtFreeVirtualMemory, shakilla_abi::SSN_NT_FREE_VIRTUAL_MEMORY);
syscall_stub!(NtDelayExecution, shakilla_abi::SSN_NT_DELAY_EXECUTION);
syscall_stub!(NtQueryPerformanceCounter, shakilla_abi::SSN_NT_QUERY_PERFORMANCE_COUNTER);
syscall_stub!(NtCreateThread, shakilla_abi::SSN_NT_CREATE_THREAD);
syscall_stub!(NtExitThread, shakilla_abi::SSN_NT_EXIT_THREAD);
syscall_stub!(NtWaitForSingleObject, shakilla_abi::SSN_NT_WAIT_FOR_SINGLE_OBJECT);
syscall_stub!(NtCreateFile, shakilla_abi::SSN_NT_CREATE_FILE);
syscall_stub!(NtQueryInformationFile, shakilla_abi::SSN_NT_QUERY_INFORMATION_FILE);
syscall_stub!(NtYieldExecution, shakilla_abi::SSN_NT_YIELD_EXECUTION);
syscall_stub!(NtTls, shakilla_abi::SSN_NT_TLS);
syscall_stub!(NtCreateEvent, shakilla_abi::SSN_NT_CREATE_EVENT);
syscall_stub!(NtSetEvent, shakilla_abi::SSN_NT_SET_EVENT);
syscall_stub!(NtResetEvent, shakilla_abi::SSN_NT_RESET_EVENT);
syscall_stub!(NtResumeThread, shakilla_abi::SSN_NT_RESUME_THREAD);
syscall_stub!(NtWaitForMultipleObjects, shakilla_abi::SSN_NT_WAIT_FOR_MULTIPLE_OBJECTS);
syscall_stub!(NtCreateProcess, shakilla_abi::SSN_NT_CREATE_PROCESS);
syscall_stub!(NtTerminateProcessEx, shakilla_abi::SSN_NT_TERMINATE_PROCESS_EX);
syscall_stub!(NtAddVectoredExceptionHandler, shakilla_abi::SSN_NT_ADD_VECTORED_EXCEPTION_HANDLER);
syscall_stub!(NtRemoveVectoredExceptionHandler, shakilla_abi::SSN_NT_REMOVE_VECTORED_EXCEPTION_HANDLER);
syscall_stub!(NtExceptionComplete, shakilla_abi::SSN_NT_EXCEPTION_COMPLETE);
syscall_stub!(NtQueryDirectoryFile, shakilla_abi::SSN_NT_QUERY_DIRECTORY_FILE);
syscall_stub!(NtCreateKey, shakilla_abi::SSN_NT_CREATE_KEY);
syscall_stub!(NtSetValueKey, shakilla_abi::SSN_NT_SET_VALUE_KEY);
syscall_stub!(NtQueryValueKey, shakilla_abi::SSN_NT_QUERY_VALUE_KEY);
syscall_stub!(NtSetThreadPriority, shakilla_abi::SSN_NT_SET_THREAD_PRIORITY);

// Socket API syscall stubs (Phase 5 - Higher-layer socket integration)
syscall_stub!(NtCreateSocket, shakilla_abi::SSN_NT_CREATE_SOCKET);
syscall_stub!(NtBindSocket, shakilla_abi::SSN_NT_BIND_SOCKET);
syscall_stub!(NtListenSocket, shakilla_abi::SSN_NT_LISTEN_SOCKET);
syscall_stub!(NtConnectSocket, shakilla_abi::SSN_NT_CONNECT_SOCKET);
syscall_stub!(NtSend, shakilla_abi::SSN_NT_SEND);
syscall_stub!(NtReceive, shakilla_abi::SSN_NT_RECEIVE);
syscall_stub!(NtCloseSocket, shakilla_abi::SSN_NT_CLOSE_SOCKET);

/// `RtlExitUserProcess(ExitStatus)` -> terminates the current process.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlExitUserProcess(exit_status: u32) -> ! {
    extern "system" {
        fn NtTerminateProcess(process_handle: usize, exit_status: u32) -> i32;
    }
    NtTerminateProcess(shakilla_abi::CURRENT_PROCESS, exit_status);
    loop {
        core::hint::spin_loop();
    }
}

/// Initial return-address target for user threads created by `CreateThread`.
///
/// The thread function returns its `DWORD` result in `EAX`; this trampoline
/// forwards it to `NtExitThread` and never returns.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlUserThreadStart() -> ! {
    naked_asm!(
        "mov rcx, rax",
        "call NtExitThread",
        "2:",
        "jmp 2b",
    )
}

/// Entry trampoline for user threads.
///
/// `SYSCALL`/`SYSRET` clobbers `RCX` with the user RIP, so the thread
/// parameter cannot live there. The kernel passes the start address in `R8`
/// and the parameter in `R10`; this thunk moves the parameter into `RCX` and
/// jumps to the start address, matching the Windows thread-start convention.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlUserThreadStartThunk() -> ! {
    naked_asm!(
        "mov rcx, r10",
        "jmp r8",
    )
}

/// Entry trampoline for the TLS callback chain.
///
/// Like `RtlUserThreadStartThunk`, `SYSCALL`/`SYSRET` clobbers `RCX` with the
/// user RIP, so the callback contract (RCX = DllHandle, RDX = reason,
/// R8 = Reserved) cannot be set up in `RCX` directly. The kernel passes the
/// DllHandle in `R10` and the first callback address in `R9`; `RDX` already
/// arrives in its register. This thunk moves the DllHandle into `RCX`,
/// zeroes `R8` (Reserved) and jumps to the first callback. No interrupts or
/// GS-base assumptions; naked leaf trampoline, clobbers only RCX/R8.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlTlsStartThunk() -> ! {
    naked_asm!(
        "mov rcx, r10",
        "xor r8d, r8d",
        "jmp r9",
    )
}
