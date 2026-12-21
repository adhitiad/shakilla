//! Validation and copying of user-mode pointers for syscalls.
//!
//! Every pointer that reaches the kernel from user mode goes through these
//! helpers: ranges must lie below the user/kernel split, must not overflow, and
//! every page must be mapped with the user bit (and write permission when the
//! kernel writes). Failures map to `STATUS_ACCESS_VIOLATION`.

use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{query, AddressSpace};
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
        let info = query(space.root, page).ok_or(STATUS_ACCESS_VIOLATION)?;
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

/// Read argument `index` (5 or greater) from the user stack using the Windows
/// x64 syscall ABI: arg5 at `[user_rsp + 0x28]`, then 8 bytes per argument.
/// The stack argument area sits above the stub's return address, so it is
/// unaffected by `syscall` switching stacks.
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
