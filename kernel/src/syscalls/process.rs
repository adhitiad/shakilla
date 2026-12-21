//! Process termination syscalls.

use super::{Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;

/// End the whole run. Status 0 prints `USER_EXIT_OK` and asks QEMU for exit
/// code 33; any other status prints `USER_EXIT_FAILURE` and asks for 35.
pub fn exit_process(exit_status: u32) -> ! {
    if exit_status == 0 {
        crate::kprintln!("USER_EXIT_OK");
        crate::qemu::exit_qemu(crate::qemu::QEMU_EXIT_SUCCESS);
    }
    crate::kprintln!("USER_EXIT_FAILURE exit={:#x}", exit_status);
    crate::qemu::exit_qemu(crate::qemu::QEMU_EXIT_FAILURE);
}

/// `NtTerminateProcess(ProcessHandle, ExitStatus)`
///
/// Only the current process pseudo handle is supported. This ends every thread
/// and the QEMU run immediately.
pub fn terminate_process(_state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let process = frame.r10;
    let exit_status = frame.rdx as u32;
    if process != CURRENT_PROCESS as u64 {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    exit_process(exit_status)
}
