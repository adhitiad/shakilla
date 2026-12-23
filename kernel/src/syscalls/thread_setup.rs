// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Mapping, TEB initialization, VMA registration and rollback for
//! `NtCreateThread` (TASK-14 Phase A split out of `threads.rs`).

use super::ProcessState;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{AddressSpace, PAGE_NX, PAGE_USER, PAGE_WRITABLE};
use crate::memory::vm::{self, VmError, VmKind, VmList, VmState, STACK_GUARD_SIZE};
use crate::win::environment::PEB_ADDR;
use shakilla_abi::{PAGE_NOACCESS, PAGE_READWRITE};

const USER_RW_NOEXEC: u64 = PAGE_USER | PAGE_WRITABLE | PAGE_NX;

// TEB field offsets (Windows x64).
const TEB_STACK_BASE: u64 = 0x08;
const TEB_STACK_LIMIT: u64 = 0x10;
const TEB_SELF: u64 = 0x30;
const TEB_UNIQUE_PROCESS: u64 = 0x40;
const TEB_UNIQUE_THREAD: u64 = 0x48;
const TEB_PEB: u64 = 0x60;

/// Map `size` zeroed user RW+NX pages at `base`, releasing already mapped pages
/// when a later allocation fails.
pub(super) fn map_pages(space: &AddressSpace, base: u64, size: u64) -> Result<(), i32> {
    let mut offset = 0u64;
    while offset < size {
        if space
            .map_new_page(base + offset, USER_RW_NOEXEC)
            .is_none()
        {
            vm::unmap_and_free(space, base, offset);
            return Err(shakilla_abi::STATUS_NO_MEMORY);
        }
        offset += PAGE_SIZE;
    }
    Ok(())
}

/// Fill the Windows TEB fields of a newly created thread.
pub(super) fn write_teb(
    space: &AddressSpace,
    teb: u64,
    pid: u64,
    tid: u64,
    stack_base: u64,
    stack_top: u64,
) -> Result<(), i32> {
    let fields = [
        (TEB_STACK_BASE, stack_top),
        (TEB_STACK_LIMIT, stack_base),
        (TEB_SELF, teb),
        (TEB_UNIQUE_PROCESS, pid),
        (TEB_UNIQUE_THREAD, tid),
        (TEB_PEB, PEB_ADDR),
    ];
    for (offset, value) in fields {
        space
            .write_u64(teb + offset, value)
            .map_err(|_| shakilla_abi::STATUS_ACCESS_VIOLATION)?;
    }
    Ok(())
}

/// Register a created thread's guard, stack and TEB in the process VMA list.
/// On failure every area inserted by this call is removed again.
pub(super) fn register_thread_regions(
    vm_list: &mut VmList,
    space: &AddressSpace,
    guard_base: u64,
    stack_base: u64,
    size: u64,
    teb: u64,
) -> Result<(), VmError> {
    vm_list.register_fixed(
        space,
        guard_base,
        STACK_GUARD_SIZE,
        PAGE_NOACCESS,
        VmKind::Guard,
        VmState::Reserved,
    )?;
    if let Err(error) = vm_list.register_fixed(
        space,
        stack_base,
        size,
        PAGE_READWRITE,
        VmKind::Stack,
        VmState::Committed,
    ) {
        vm_list.remove_fixed(guard_base);
        return Err(error);
    }
    if let Err(error) = vm_list.register_fixed(
        space,
        teb,
        PAGE_SIZE,
        PAGE_READWRITE,
        VmKind::Teb,
        VmState::Committed,
    ) {
        vm_list.remove_fixed(stack_base);
        vm_list.remove_fixed(guard_base);
        return Err(error);
    }
    Ok(())
}

/// Undo the mappings and VMA records of a thread that was never published.
pub(super) fn rollback_thread(
    state: &mut ProcessState,
    guard_base: u64,
    stack_base: u64,
    size: u64,
    teb: u64,
) {
    state.vm.remove_fixed(teb);
    state.vm.remove_fixed(stack_base);
    state.vm.remove_fixed(guard_base);
    vm::unmap_and_free(&state.space, teb, PAGE_SIZE);
    vm::unmap_and_free(&state.space, stack_base, size);
}
