//! Validation and copying of user-mode pointers for syscalls.
//!
//! Every pointer that reaches the kernel from user mode goes through these
//! helpers: ranges must lie below the user/kernel split, must not overflow, and
//! every page must be mapped as user (and writable when the kernel writes).
//! Failures map to `STATUS_ACCESS_VIOLATION`.

use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::{phys_to_virt, PAGE_SIZE};
use crate::memory::paging::{query, resolve_demand_zero, AddressSpace, PageInfo};
use alloc::vec::Vec;
use shakilla_abi::*;

/// Exclusive upper bound of the user address range used by Shakilla.
pub const USER_LIMIT: u64 = 0x0000_8000_0000_0000;
/// Largest single syscall I/O transfer accepted by the kernel.
#[allow(dead_code)]
pub const MAX_TRANSFER: usize = 16 * 1024 * 1024;

/// Validate one user page at access time. Demand-zero markers are resolved
/// exactly like a first user access would. This is the per-page primitive used
/// by copy helpers so check and access happen in one step (no check-then-copy
/// window).
fn validated_page(space: &AddressSpace, page: u64, write: bool) -> Result<PageInfo, i32> {
    let info = match query(space.root, page) {
        Some(info) => info,
        None => {
            if !resolve_demand_zero(space, page, write, false) {
                return Err(STATUS_ACCESS_VIOLATION);
            }
            query(space.root, page).ok_or(STATUS_ACCESS_VIOLATION)?
        }
    };
    if !info.user || (write && !info.writable) {
        return Err(STATUS_ACCESS_VIOLATION);
    }
    Ok(info)
}

fn checked_range(va: u64, len: usize) -> Result<u64, i32> {
    if len == 0 {
        return Ok(0);
    }
    let end = va
        .checked_add(len as u64)
        .ok_or(STATUS_ACCESS_VIOLATION)?;
    if va >= USER_LIMIT || end > USER_LIMIT || end < va {
        return Err(STATUS_ACCESS_VIOLATION);
    }
    Ok(end)
}

/// Preflight range validation (no copy). Useful to reject bad pointers before
/// side effects. This is NOT a security barrier on its own: actual user-memory
/// access must go through the copy/read/write helpers, which revalidate each
/// page at the moment of access.
pub fn check_range(space: &AddressSpace, va: u64, len: usize, write: bool) -> Result<(), i32> {
    let end = checked_range(va, len)?;
    if len == 0 {
        return Ok(());
    }
    let mut page = va & !(PAGE_SIZE - 1);
    while page < end {
        let _ = validated_page(space, page, write)?;
        page = page
            .checked_add(PAGE_SIZE)
            .ok_or(STATUS_ACCESS_VIOLATION)?;
    }
    Ok(())
}

/// Copy bytes from user memory into `out`, validating each page at access.
pub fn copy_from_user(space: &AddressSpace, va: u64, out: &mut [u8]) -> Result<(), i32> {
    let _ = checked_range(va, out.len())?;
    let mut done = 0usize;
    while done < out.len() {
        let cursor = va + done as u64;
        let page = cursor & !(PAGE_SIZE - 1);
        let info = validated_page(space, page, false)?;
        let page_offset = (cursor - page) as usize;
        let chunk = (out.len() - done).min(PAGE_SIZE as usize - page_offset);
        let src = info.pa & !(PAGE_SIZE - 1);
        // SAFETY: `src + page_offset` is inside a frame validated as user-readable.
        unsafe {
            core::ptr::copy_nonoverlapping(
                phys_to_virt(src + page_offset as u64) as *const u8,
                out.as_mut_ptr().add(done),
                chunk,
            );
        }
        done += chunk;
    }
    Ok(())
}

/// Copy bytes from kernel memory into user memory, validating each page at access.
pub fn copy_to_user(space: &AddressSpace, va: u64, data: &[u8]) -> Result<(), i32> {
    let _ = checked_range(va, data.len())?;
    let mut done = 0usize;
    while done < data.len() {
        let cursor = va + done as u64;
        let page = cursor & !(PAGE_SIZE - 1);
        let info = validated_page(space, page, true)?;
        let page_offset = (cursor - page) as usize;
        let chunk = (data.len() - done).min(PAGE_SIZE as usize - page_offset);
        let dst = info.pa & !(PAGE_SIZE - 1);
        // SAFETY: `dst + page_offset` is inside a frame validated as user-writable.
        unsafe {
            core::ptr::copy_nonoverlapping(
                data.as_ptr().add(done),
                phys_to_virt(dst + page_offset as u64) as *mut u8,
                chunk,
            );
        }
        done += chunk;
    }
    Ok(())
}

/// Copy `len` bytes from user memory into a kernel buffer.
#[allow(dead_code)]
pub fn read_bytes(space: &AddressSpace, va: u64, len: usize) -> Result<Vec<u8>, i32> {
    if len > MAX_TRANSFER {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let mut buffer = alloc::vec![0u8; len];
    copy_from_user(space, va, &mut buffer)?;
    Ok(buffer)
}

/// Copy bytes from kernel memory into validated user memory.
pub fn write_bytes(space: &AddressSpace, va: u64, data: &[u8]) -> Result<(), i32> {
    copy_to_user(space, va, data)
}

/// Read a 64-bit value from validated user memory.
pub fn read_u64(space: &AddressSpace, va: u64) -> Result<u64, i32> {
    let mut buf = [0u8; 8];
    copy_from_user(space, va, &mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

/// Write a 64-bit value into validated user memory.
pub fn write_u64(space: &AddressSpace, va: u64, value: u64) -> Result<(), i32> {
    copy_to_user(space, va, &value.to_le_bytes())
}


/// Read a 16-bit value from validated user memory.
pub fn read_u16(space: &AddressSpace, va: u64) -> Result<u16, i32> {
    let mut buf = [0u8; 2];
    copy_from_user(space, va, &mut buf)?;
    Ok(u16::from_le_bytes(buf))
}

/// Write a 32-bit value into validated user memory.
pub fn write_u32(space: &AddressSpace, va: u64, value: u32) -> Result<(), i32> {
    copy_to_user(space, va, &value.to_le_bytes())
}

/// Write a 16-bit value into validated user memory.
pub fn write_u16(space: &AddressSpace, va: u64, value: u16) -> Result<(), i32> {
    copy_to_user(space, va, &value.to_le_bytes())
}

/// Read `units` UTF-16 code units from validated user memory.
pub fn read_wstr(space: &AddressSpace, va: u64, units: usize) -> Result<Vec<u16>, i32> {
    let bytes = units.checked_mul(2).ok_or(STATUS_INVALID_PARAMETER)?;
    let mut raw = alloc::vec![0u8; bytes];
    copy_from_user(space, va, &mut raw)?;
    let mut out = Vec::with_capacity(units);
    for chunk in raw.chunks_exact(2) {
        out.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    Ok(out)
}

/// Read stack argument `index` (5 or greater) as a 32-bit value.
pub fn stack_arg_u32(
    space: &AddressSpace,
    frame: &SyscallFrame,
    index: usize,
) -> Result<u32, i32> {
    stack_arg(space, frame, index).map(|value| value as u32)
}

/// Read argument `index` (5 or greater) from the user stack (Windows x64 ABI).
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
