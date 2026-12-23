//! Virtual-memory syscalls: NtAllocateVirtualMemory and NtFreeVirtualMemory.

use super::{user, Allocation, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::{self, PAGE_SIZE};
use crate::memory::paging::{PAGE_NX, PAGE_USER, PAGE_WRITABLE};
use shakilla_abi::*;

/// Search window for zero-based allocations (64 KiB granularity, like the
/// Windows allocation granularity).
const ALLOC_START: u64 = 0x0000_0000_7000_0000;
const ALLOC_END: u64 = 0x0000_0000_7F00_0000;
const ALLOC_GRANULARITY: u64 = 0x10000;
/// Upper bound for one allocation request.
const MAX_ALLOCATION: u64 = 256 * 1024 * 1024;

/// Translate a Win32 `flProtect` value into page-table flags.
fn protection_flags(protect: u32) -> Option<u64> {
    let base = protect & 0xFF;
    let flags = match base {
        PAGE_NOACCESS => PAGE_NX,
        PAGE_READONLY => PAGE_USER | PAGE_NX,
        PAGE_READWRITE => PAGE_USER | PAGE_WRITABLE | PAGE_NX,
        PAGE_EXECUTE => PAGE_USER,
        PAGE_EXECUTE_READ => PAGE_USER,
        PAGE_EXECUTE_READWRITE => PAGE_USER | PAGE_WRITABLE,
        _ => return None,
    };
    Some(flags)
}

/// Unmap `[base, base + size)` and release the frames. Used for rollback
/// when a syscall fails after mapping part of a region.
pub(crate) fn unmap_and_free(space: &crate::memory::paging::AddressSpace, base: u64, size: u64) {
    let mut offset = 0u64;
    while offset < size {
        if let Some(pa) = space.unmap_page(base + offset) {
            // SAFETY: The page was mapped earlier in this address space by
            // the failing syscall's own allocation path and is now
            // unreachable from any virtual address.
            unsafe {
                let _ = frame::free_frame(pa);
            }
        }
        offset += PAGE_SIZE;
    }
}

/// `NtAllocateVirtualMemory(ProcessHandle, BaseAddress, ZeroBits, RegionSize,
///                          AllocationType, Protect)`
///
/// Supports `MEM_RESERVE | MEM_COMMIT` together, zero-based or explicit base
/// addresses, and the standard page protections.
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
    if allocation_type & (MEM_RESERVE | MEM_COMMIT) != (MEM_RESERVE | MEM_COMMIT)
        || allocation_type & !(MEM_RESERVE | MEM_COMMIT) != 0
    {
        return Outcome::Status(STATUS_NOT_SUPPORTED);
    }
    let Some(flags) = protection_flags(protect) else {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    };

    // Both in/out parameters must be writable before anything is mapped.
    if let Err(status) = user::check_range(&state.space, base_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, size_ptr, 8, true) {
        return Outcome::Status(status);
    }
    let requested_base = match user::read_u64(&state.space, base_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let requested_size = match user::read_u64(&state.space, size_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    if requested_size == 0 || requested_size > MAX_ALLOCATION {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let size = match requested_size.checked_add(PAGE_SIZE - 1) {
        Some(value) => value & !(PAGE_SIZE - 1),
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    if size > MAX_ALLOCATION {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    let base = if requested_base == 0 {
        match state
            .space
            .find_free_region(ALLOC_START, ALLOC_END, size, ALLOC_GRANULARITY)
        {
            Some(address) => address,
            None => return Outcome::Status(STATUS_NO_MEMORY),
        }
    } else {
        if requested_base & (PAGE_SIZE - 1) != 0 || requested_base >= user::USER_LIMIT {
            return Outcome::Status(STATUS_INVALID_PARAMETER);
        }
        match requested_base.checked_add(size) {
            Some(end) if end <= user::USER_LIMIT => {}
            _ => return Outcome::Status(STATUS_CONFLICTING_ADDRESSES),
        }
        if !state.space.is_range_free(requested_base, size) {
            return Outcome::Status(STATUS_CONFLICTING_ADDRESSES);
        }
        requested_base
    };

    let mut mapped = 0u64;
    while mapped < size {
        if state
            .space
            .map_new_page(base + mapped, flags)
            .is_none()
        {
            unmap_and_free(&state.space, base, mapped);
            return Outcome::Status(STATUS_NO_MEMORY);
        }
        mapped += PAGE_SIZE;
    }

    if let Err(status) = user::write_u64(&state.space, base_ptr, base) {
        unmap_and_free(&state.space, base, size);
        return Outcome::Status(status);
    }
    if let Err(status) = user::write_u64(&state.space, size_ptr, size) {
        unmap_and_free(&state.space, base, size);
        return Outcome::Status(status);
    }
    state.allocations.push(Allocation { base, size });
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtFreeVirtualMemory(ProcessHandle, BaseAddress, RegionSize, FreeType)`
///
/// Supports `MEM_RELEASE` of regions created by `NtAllocateVirtualMemory`;
/// `MEM_DECOMMIT` is not implemented yet.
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
    if free_type & MEM_RELEASE == 0 {
        return Outcome::Status(if free_type & MEM_DECOMMIT != 0 {
            STATUS_NOT_SUPPORTED
        } else {
            STATUS_INVALID_PARAMETER
        });
    }
    if region_size != 0 || free_type & !MEM_RELEASE != 0 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let Some(index) = state.allocations.iter().position(|entry| entry.base == base) else {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    };
    let allocation = state.allocations.remove(index);
    unmap_and_free(&state.space, allocation.base, allocation.size);
    Outcome::Status(STATUS_SUCCESS)
}
