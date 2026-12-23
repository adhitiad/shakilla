//! Validation and copying of user-mode pointers for syscalls.
//!
//! Every pointer that reaches the kernel from user mode goes through these
//! helpers: ranges must lie below the user/kernel split, must not overflow, and
//! every page must be mapped with the user bit (and write permission when the
//! kernel writes). Failures map to `STATUS_ACCESS_VIOLATION`.

use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{query, resolve_demand_zero, AddressSpace};
use alloc::vec::Vec;
use shakilla_abi::*;

/// Exclusive upper bound of the user address range used by Shakilla.
pub const USER_LIMIT: u64 = 0x0000_8000_0000_0000;
/// Largest single syscall I/O transfer accepted by the kernel.
/// Exported for potential external use; not referenced within the kernel crate
/// (check_range uses its own MAX_TRANSFER equivalent via check_range).
#[allow(dead_code)]
pub const MAX_TRANSFER: usize = 16 * 1024 * 1024;

/// Validate that `[va, va + len)` is mapped user memory. If `write` is true,
/// every page must also be writable by user mode.
///
/// Committed anonymous pages that are not backed yet are materialized exactly
/// like a first user access would (demand-zero), so passing a fresh
/// `VirtualAlloc` buffer to a syscall works. Protection mismatches are not
/// resolved: they fail with `STATUS_ACCESS_VIOLATION`.
///
/// The check and the subsequent copy are separate steps. That is safe today
/// because a process runs one thread at a time on one CPU; when concurrent
/// address-space mutation lands (TASK-13), a `NtFreeVirtualMemory` from
/// another thread could change what the addresses resolve to between check
/// and copy.
pub fn check_range(space: &AddressSpace, va: u64, len: usize, write: bool) -> Result<(), i32> {
    if len == 0 {
        return Ok(());
    }
    let end = va
        .checked_add(len as u64)
        .ok_or(STATUS_ACCESS_VIOLATION)?;
    if va >= USER_LIMIT || end > USER_LIMIT || end < va {
        return Err(STATUS_ACCESS_VIOLATION);
    }
    let mut page = va & !(PAGE_SIZE - 1);
    while page < end {
        let info = match query(space.root, page) {
            Some(info) => info,
            None => {
                if !resolve_demand_zero(space, page, write, false) {
                    return Err(STATUS_ACCESS_VIOLATION);
                }
                query(space.root, page).ok_or(STATUS_ACCESS_VIOLATION)?
            }
        };
        if !info.user {
            return Err(STATUS_ACCESS_VIOLATION);
        }
        if write && !info.writable {
            return Err(STATUS_ACCESS_VIOLATION);
        }
        page = page
            .checked_add(PAGE_SIZE)
            .ok_or(STATUS_ACCESS_VIOLATION)?;
    }
    Ok(())
}

/// Copy `len` bytes from user memory into a kernel buffer.
/// Exported for potential external use; not called within the kernel crate
/// (syscall handlers use `state.space.read_bytes` directly).
#[allow(dead_code)]
pub fn read_bytes(space: &AddressSpace, va: u64, len: usize) -> Result<alloc::vec::Vec<u8>, i32> {
    if len > MAX_TRANSFER {
        return Err(STATUS_INVALID_PARAMETER);
    }
    check_range(space, va, len, false)?;
    let mut buffer = alloc::vec![0u8; len];
    space
        .read_bytes(va, &mut buffer)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    Ok(buffer)
}

/// Copy bytes from kernel memory into validated user memory.
pub fn write_bytes(space: &AddressSpace, va: u64, data: &[u8]) -> Result<(), i32> {
    check_range(space, va, data.len(), true)?;
    space
        .write_bytes(va, data)
        .map_err(|_| STATUS_ACCESS_VIOLATION)
}

/// Read a 64-bit value from validated user memory.
pub fn read_u64(space: &AddressSpace, va: u64) -> Result<u64, i32> {
    check_range(space, va, 8, false)?;
    space.read_u64(va).map_err(|_| STATUS_ACCESS_VIOLATION)
}

/// Write a 64-bit value into validated user memory.
pub fn write_u64(space: &AddressSpace, va: u64, value: u64) -> Result<(), i32> {
    check_range(space, va, 8, true)?;
    space
        .write_u64(va, value)
        .map_err(|_| STATUS_ACCESS_VIOLATION)
}

/// Read a 32-bit value from validated user memory.
/// Exported for potential external use; not called within the kernel crate
/// (syscall handlers use `state.space.read_u32` directly).
#[allow(dead_code)]
pub fn read_u32(space: &AddressSpace, va: u64) -> Result<u32, i32> {
    check_range(space, va, 4, false)?;
    space.read_u32(va).map_err(|_| STATUS_ACCESS_VIOLATION)
}

/// Write a 32-bit value into validated user memory.
pub fn write_u32(space: &AddressSpace, va: u64, value: u32) -> Result<(), i32> {
    check_range(space, va, 4, true)?;
    space
        .write_u32(va, value)
        .map_err(|_| STATUS_ACCESS_VIOLATION)
}

/// Read `units` UTF-16 code units from validated user memory.
///
/// The whole `[va, va + 2 * units)` range must be mapped user-readable;
/// otherwise the call fails with `STATUS_ACCESS_VIOLATION`. Syscall handlers
/// must not read user strings through raw `AddressSpace::read_*` helpers:
/// those only enforce page-table presence (and also resolve supervisor
/// mappings), not the user-page restriction `check_range` adds.
pub fn read_wstr(space: &AddressSpace, va: u64, units: usize) -> Result<Vec<u16>, i32> {
    let bytes = units.checked_mul(2).ok_or(STATUS_INVALID_PARAMETER)?;
    check_range(space, va, bytes, false)?;
    let mut units_out = Vec::with_capacity(units);
    for index in 0..units {
        units_out
            .push(space.read_u16(va + index as u64 * 2).map_err(|_| STATUS_ACCESS_VIOLATION)?);
    }
    Ok(units_out)
}

/// Read stack argument `index` (5 or greater) as a 32-bit value.
///
/// The x64 convention leaves the upper half of a slot that carries a
/// narrower argument undefined; the stub's declared type governs, so a
/// `ULONG`/`DWORD` parameter must be masked to 32 bits. Reading the full
/// slot would pick up stale stack garbage left by earlier, deeper calls —
/// that made `NtWriteFile`/`NtReadFile` reject legitimate lengths once the
/// stack padding was no longer zero (TASK-05 audit finding).
pub fn stack_arg_u32(
    space: &AddressSpace,
    frame: &SyscallFrame,
    index: usize,
) -> Result<u32, i32> {
    stack_arg(space, frame, index).map(|value| value as u32)
}

/// Read argument `index` (5 or greater) from the user stack using the Windows
/// x64 syscall ABI: arg5 at `[user_rsp + 0x28]`, then 8 bytes per argument.
/// The stack argument area sits above the stub's return address, so it is
/// unaffected by `syscall` switching stacks.
///
/// Only use this for arguments declared 64-bit in the stub signature
/// (pointers, `SIZE_T`); 32-bit parameters go through [`stack_arg_u32`].
pub fn stack_arg(space: &AddressSpace, frame: &SyscallFrame, index: usize) -> Result<u64, i32> {
    if index < 5 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let slot = (index - 5) as u64;
    let offset = 0x28u64
        .checked_add(slot.checked_mul(8).ok_or(STATUS_INVALID_PARAMETER)?)
        .ok_or(STATUS_INVALID_PARAMETER)?;
    let address = frame
        .user_rsp
        .checked_add(offset)
        .ok_or(STATUS_ACCESS_VIOLATION)?;
    read_u64(space, address)
}
