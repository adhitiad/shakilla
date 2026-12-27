//! Virtual-memory syscalls: NtAllocateVirtualMemory and NtFreeVirtualMemory.
//!
//! The allocator semantics live in [`crate::memory::vm`]: this module only
//! validates user arguments, translates VMA errors to NTSTATUS, and rolls a
//! partially applied request back so a failed syscall never leaves a
//! reservation or committed range behind.

use super::{user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::vm::{self, VmError, VmKind};
use shakilla_abi::*;

/// Map a VMA failure to the NTSTATUS a Windows caller expects.
fn status_from_vm_error(error: VmError) -> i32 {
    match error {
        VmError::InvalidRange | VmError::NotFound | VmError::WrongState | VmError::WrongOrigin => {
            STATUS_INVALID_PARAMETER
        }
        VmError::Conflict | VmError::PageTable => STATUS_CONFLICTING_ADDRESSES,
        VmError::OutOfMemory => STATUS_NO_MEMORY,
    }
}

/// Round a user size up to whole pages.
fn round_up_to_page(size: u64) -> Option<u64> {
    size.checked_add(PAGE_SIZE - 1)
        .map(|value| value & !(PAGE_SIZE - 1))
}

/// `NtAllocateVirtualMemory(ProcessHandle, BaseAddress, ZeroBits, RegionSize,
///                          AllocationType, Protect)`
///
/// Supports `MEM_RESERVE`, `MEM_COMMIT` and both together at a zero-based or
/// explicit base address, with the standard page protections.
pub fn allocate_virtual_memory(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    if frame.r10 != CURRENT_PROCESS as u64 {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    if frame.r8 > 16 {
        return Outcome::Status(STATUS_INVALID_PARAMETER); // ZeroBits beyond 64 KiB alignment
    }
    let base_ptr = frame.rdx;
    let size_ptr = frame.r9;
    let allocation_type = match user::stack_arg_u32(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let protect = match user::stack_arg_u32(&state.space, frame, 6) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    // MEM_TOP_DOWN, MEM_RESET, MEM_PHYSICAL, MEM_LARGE_PAGES and friends are
    // not implemented; reject them instead of silently ignoring flags.
    if allocation_type & !(MEM_RESERVE | MEM_COMMIT) != 0 {
        return Outcome::Status(STATUS_NOT_SUPPORTED);
    }
    if allocation_type & (MEM_RESERVE | MEM_COMMIT) == 0 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if vm::protection_flags(protect).is_none() {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    // Both in/out parameters must be writable before anything is mapped.
    if let Err(status) = user::check_range(&state.space, base_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, size_ptr, 8, true) {
        return Outcome::Status(status);
    }
    let mut requested_base = match user::read_u64(&state.space, base_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    // ZeroBits rounds the base up to 2^ZeroBits alignment when specified.
    if frame.r8 > 0 {
        let align = 1u64 << frame.r8;
        requested_base = (requested_base + align - 1) & !(align - 1);
    }
    let requested_size = match user::read_u64(&state.space, size_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    if requested_size == 0 || requested_size > vm::MAX_REGION {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let size = match round_up_to_page(requested_size) {
        Some(value) if value <= vm::MAX_REGION => value,
        _ => return Outcome::Status(STATUS_NO_MEMORY),
    };

    let reserve = allocation_type & MEM_RESERVE != 0;
    let commit = allocation_type & MEM_COMMIT != 0;
    // Committing needs an address: either a base given by the caller or one
    // just reserved by this call.
    if commit && !reserve && requested_base == 0 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    let base = if reserve {
        match state
            .vm
            .reserve(&state.space, requested_base, size, protect, VmKind::Private)
        {
            Ok(chosen) => chosen,
            Err(error) => return Outcome::Status(status_from_vm_error(error)),
        }
    } else {
        requested_base
    };

    if commit {
        if let Err(error) = state.vm.commit(&state.space, base, size, protect) {
            if reserve {
                let _ = state.vm.release(&state.space, base);
            }
            return Outcome::Status(status_from_vm_error(error));
        }
    }

    let rollback = |state: &mut ProcessState| {
        if commit {
            let _ = state.vm.decommit(&state.space, base, size);
        }
        if reserve {
            let _ = state.vm.release(&state.space, base);
        }
    };
    if let Err(status) = user::write_u64(&state.space, base_ptr, base) {
        rollback(state);
        return Outcome::Status(status);
    }
    if let Err(status) = user::write_u64(&state.space, size_ptr, size) {
        rollback(state);
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtFreeVirtualMemory(ProcessHandle, BaseAddress, RegionSize, FreeType)`
///
/// `MEM_DECOMMIT` releases the pages of a range but keeps its reservation;
/// `MEM_RELEASE` removes the whole reservation (base must be the reservation
/// base and the size must be zero).
pub fn free_virtual_memory(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    if frame.r10 != CURRENT_PROCESS as u64 {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    let base_ptr = frame.rdx;
    let size_ptr = frame.r8;
    let free_type = frame.r9 as u32;
    if let Err(status) = user::check_range(&state.space, base_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, size_ptr, 8, true) {
        return Outcome::Status(status);
    }
    let base = match user::read_u64(&state.space, base_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let region_size = match user::read_u64(&state.space, size_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    if free_type & MEM_RELEASE != 0 {
        if free_type & !MEM_RELEASE != 0 || region_size != 0 {
            return Outcome::Status(STATUS_INVALID_PARAMETER);
        }
        return match state.vm.release(&state.space, base) {
            Ok(()) => Outcome::Status(STATUS_SUCCESS),
            Err(error) => Outcome::Status(status_from_vm_error(error)),
        };
    }
    if free_type & MEM_DECOMMIT != 0 {
        if free_type & !MEM_DECOMMIT != 0 || region_size == 0 {
            return Outcome::Status(STATUS_INVALID_PARAMETER);
        }
        let Some(size) = round_up_to_page(region_size) else {
            return Outcome::Status(STATUS_INVALID_PARAMETER);
        };
        return match state.vm.decommit(&state.space, base, size) {
            Ok(()) => Outcome::Status(STATUS_SUCCESS),
            Err(error) => Outcome::Status(status_from_vm_error(error)),
        };
    }
    Outcome::Status(STATUS_INVALID_PARAMETER)
}
