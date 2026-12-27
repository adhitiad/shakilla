//! User-mode TEB/PEB/ProcessParameters setup for a new process.
//!
//! Source layouts (Windows x64):
//!   TEB:  NT_TIB.StackBase = +0x08, StackLimit = +0x10, Self = +0x30;
//!         ClientId.UniqueProcess = +0x40, UniqueThread = +0x48;
//!         ProcessEnvironmentBlock = +0x60; LastErrorValue = +0x68.
//!   PEB:  ImageBaseAddress = +0x10; ProcessParameters = +0x20.
//!   RTL_USER_PROCESS_PARAMETERS (CURDIR is 0x18 bytes):
//!         StandardInput/Output/Error = +0x20/+0x28/+0x30;
//!         DllPath = +0x50, ImagePathName = +0x60, CommandLine = +0x70.
//!   UNICODE_STRING: Length +0x00, MaximumLength +0x02, Buffer +0x08.

use super::super::memory::paging::{
    AddressSpace, PAGE_NX, PAGE_USER, PAGE_WRITABLE,
};
use super::super::memory::vm::{VmError, VmKind, VmList, VmState, STACK_GUARD_SIZE};
use shakilla_abi::{PAGE_NOACCESS, PAGE_READWRITE};

/// Values filled into the user-mode environment structures.
pub struct Environment {
    /// Address of the TEB (also the user GS base).
    pub teb: u64,
    /// Initial user RSP: `STACK_TOP - 8` so RSP % 16 == 8 at the PE entry.
    pub initial_rsp: u64,
}

/// Window x64 stack selector offsets used by the CPU.
pub const STACK_BASE: u64 = 0x0000_0000_5000_0000;
pub const STACK_SIZE: u64 = 0x0010_0000; // 1 MiB
pub const STACK_TOP: u64 = STACK_BASE + STACK_SIZE;

/// User-mode data pages for the process environment.
pub const TEB_ADDR: u64 = 0x0000_0000_6000_0000;
pub const PEB_ADDR: u64 = 0x0000_0000_6000_1000;
pub const PARAMS_ADDR: u64 = 0x0000_0000_6000_2000;
pub const STRINGS_ADDR: u64 = 0x0000_0000_6000_3000;
const STRINGS_SIZE: u64 = 0x2000;
const PAGE_SIZE: u64 = 0x1000;

const USER_RW_NOEXEC: u64 = PAGE_WRITABLE | PAGE_USER | PAGE_NX;

const TEB_STACK_BASE: u64 = 0x08;
const TEB_STACK_LIMIT: u64 = 0x10;
const TEB_SELF: u64 = 0x30;
const TEB_UNIQUE_PROCESS: u64 = 0x40;
const TEB_UNIQUE_THREAD: u64 = 0x48;
const TEB_PEB: u64 = 0x60;

const PEB_IMAGE_BASE: u64 = 0x10;
const PEB_PROCESS_PARAMETERS: u64 = 0x20;

const PARAMS_MAX_LENGTH: u64 = 0x00;
const PARAMS_LENGTH: u64 = 0x04;
const PARAMS_STD_INPUT: u64 = 0x20;
const PARAMS_STD_OUTPUT: u64 = 0x28;
const PARAMS_STD_ERROR: u64 = 0x30;
const PARAMS_DLL_PATH: u64 = 0x50;
const PARAMS_IMAGE_PATH: u64 = 0x60;
const PARAMS_COMMAND_LINE: u64 = 0x70;

#[derive(Clone, Copy)]
struct UnicodeStringInfo {
    length: u16,
    maximum_length: u16,
    buffer: u64,
}

struct StringArena<'a> {
    space: &'a AddressSpace,
    cursor: u64,
    end: u64,
}

impl<'a> StringArena<'a> {
    fn new(space: &'a AddressSpace) -> Self {
        Self {
            space,
            cursor: STRINGS_ADDR,
            end: STRINGS_ADDR + STRINGS_SIZE,
        }
    }

    fn push(&mut self, text: &str) -> Result<UnicodeStringInfo, &'static str> {
        let units = text.encode_utf16().count();
        if units > 0x7FFF {
            return Err("user string too long");
        }
        let bytes = (units + 1) * 2;
        if self.cursor + bytes as u64 > self.end {
            return Err("user strings arena is full");
        }
        let buffer = self.cursor;
        let mut offset = 0u64;
        for unit in text.encode_utf16() {
            crate::syscalls::user::write_u16(self.space,buffer + offset, unit)
                .map_err(|_| "failed to write user string")?;
            offset += 2;
        }
        crate::syscalls::user::write_u16(self.space,buffer + offset, 0)
            .map_err(|_| "failed to write string terminator")?;
        self.cursor += bytes as u64;
        Ok(UnicodeStringInfo {
            length: (units * 2) as u16,
            maximum_length: bytes as u16,
            buffer,
        })
    }
}

fn write_unicode_string_header(
    space: &AddressSpace,
    at: u64,
    info: UnicodeStringInfo,
) -> Result<(), &'static str> {
    crate::syscalls::user::write_u16(space,at, info.length)
        .map_err(|_| "failed to write UNICODE_STRING.Length")?;
    crate::syscalls::user::write_u16(space,at + 2, info.maximum_length)
        .map_err(|_| "failed to write UNICODE_STRING.MaximumLength")?;
    crate::syscalls::user::write_u32(space,at + 4, 0)
        .map_err(|_| "failed to write UNICODE_STRING padding")?;
    crate::syscalls::user::write_u64(space,at + 8, info.buffer)
        .map_err(|_| "failed to write UNICODE_STRING.Buffer")?;
    Ok(())
}

fn map_user_pages(
    space: &AddressSpace,
    base: u64,
    pages: u64,
    flags: u64,
) -> Result<(), &'static str> {
    for index in 0..pages {
        space
            .map_new_page(base + index * PAGE_SIZE, flags)
            .ok_or("out of memory mapping user pages")?;
    }
    Ok(())
}

/// Map the user stack, TEB, PEB, process parameters and strings, then fill in
/// the Windows structures. Returns the TEB address to install as GS base.
pub fn setup_process(
    space: &AddressSpace,
    exe_base: u64,
    image_path: &str,
    command_line: &str,
    process_id: u64,
    thread_id: u64,
) -> Result<Environment, &'static str> {
    map_user_pages(space, STACK_BASE, STACK_SIZE / PAGE_SIZE, USER_RW_NOEXEC)?;
    map_user_pages(space, TEB_ADDR, 1, USER_RW_NOEXEC)?;
    map_user_pages(space, PEB_ADDR, 1, USER_RW_NOEXEC)?;
    map_user_pages(space, PARAMS_ADDR, 1, USER_RW_NOEXEC)?;
    map_user_pages(space, STRINGS_ADDR, STRINGS_SIZE / PAGE_SIZE, USER_RW_NOEXEC)?;

    let mut arena = StringArena::new(space);
    let image_path_info = arena.push(image_path)?;
    let command_line_info = arena.push(command_line)?;
    let dll_path_info = arena.push("C:\\Shakilla\\System32")?;

    // Initial return address slot so RSP % 16 == 8 at the PE entry point.
    let initial_rsp = STACK_TOP - 8;
    crate::syscalls::user::write_u64(space,initial_rsp, 0)
        .map_err(|_| "failed to initialize user stack")?;

    // TEB
    crate::syscalls::user::write_u64(space,TEB_ADDR + TEB_STACK_BASE, STACK_TOP)
        .map_err(|_| "failed to write TEB.StackBase")?;
    crate::syscalls::user::write_u64(space,TEB_ADDR + TEB_STACK_LIMIT, STACK_BASE)
        .map_err(|_| "failed to write TEB.StackLimit")?;
    crate::syscalls::user::write_u64(space,TEB_ADDR + TEB_SELF, TEB_ADDR)
        .map_err(|_| "failed to write TEB.Self")?;
    crate::syscalls::user::write_u64(space,TEB_ADDR + TEB_UNIQUE_PROCESS, process_id)
        .map_err(|_| "failed to write TEB.ClientId.UniqueProcess")?;
    crate::syscalls::user::write_u64(space,TEB_ADDR + TEB_UNIQUE_THREAD, thread_id)
        .map_err(|_| "failed to write TEB.ClientId.UniqueThread")?;
    crate::syscalls::user::write_u64(space,TEB_ADDR + TEB_PEB, PEB_ADDR)
        .map_err(|_| "failed to write TEB.ProcessEnvironmentBlock")?;

    // PEB
    crate::syscalls::user::write_u64(space,PEB_ADDR + PEB_IMAGE_BASE, exe_base)
        .map_err(|_| "failed to write PEB.ImageBaseAddress")?;
    crate::syscalls::user::write_u64(space,PEB_ADDR + PEB_PROCESS_PARAMETERS, PARAMS_ADDR)
        .map_err(|_| "failed to write PEB.ProcessParameters")?;

    // RTL_USER_PROCESS_PARAMETERS
    crate::syscalls::user::write_u32(space,PARAMS_ADDR + PARAMS_MAX_LENGTH, 0x400)
        .map_err(|_| "failed to write ProcessParameters")?;
    crate::syscalls::user::write_u32(space,PARAMS_ADDR + PARAMS_LENGTH, 0x400)
        .map_err(|_| "failed to write ProcessParameters")?;
    crate::syscalls::user::write_u64(space,PARAMS_ADDR + PARAMS_STD_INPUT, shakilla_abi::HANDLE_STDIN as u64)
        .map_err(|_| "failed to write ProcessParameters")?;
    crate::syscalls::user::write_u64(space,
            PARAMS_ADDR + PARAMS_STD_OUTPUT,
            shakilla_abi::HANDLE_STDOUT as u64,
        )
        .map_err(|_| "failed to write ProcessParameters")?;
    crate::syscalls::user::write_u64(space,
            PARAMS_ADDR + PARAMS_STD_ERROR,
            shakilla_abi::HANDLE_STDERR as u64,
        )
        .map_err(|_| "failed to write ProcessParameters")?;
    write_unicode_string_header(space, PARAMS_ADDR + PARAMS_DLL_PATH, dll_path_info)?;
    write_unicode_string_header(space, PARAMS_ADDR + PARAMS_IMAGE_PATH, image_path_info)?;
    write_unicode_string_header(space, PARAMS_ADDR + PARAMS_COMMAND_LINE, command_line_info)?;

    Ok(Environment {
        teb: TEB_ADDR,
        initial_rsp,
    })
}

/// Register the stack, guard and environment pages mapped by
/// [`setup_process`] in the process VMA list (TASK-14). The guard owns the
/// addresses below the stack without mapping a page, so a fault there is
/// distinguishable from a demand-zero fault.
pub fn register_regions(vm: &mut VmList, space: &AddressSpace) -> Result<(), VmError> {
    let guard_base = STACK_BASE - STACK_GUARD_SIZE;
    vm.register_fixed(
        space,
        guard_base,
        STACK_GUARD_SIZE,
        PAGE_NOACCESS,
        VmKind::Guard,
        VmState::Reserved,
    )?;
    vm.register_fixed(
        space,
        STACK_BASE,
        STACK_SIZE,
        PAGE_READWRITE,
        VmKind::Stack,
        VmState::Committed,
    )?;
    vm.register_fixed(
        space,
        TEB_ADDR,
        PAGE_SIZE,
        PAGE_READWRITE,
        VmKind::Teb,
        VmState::Committed,
    )?;
    for address in [PEB_ADDR, PARAMS_ADDR] {
        vm.register_fixed(
            space,
            address,
            PAGE_SIZE,
            PAGE_READWRITE,
            VmKind::Environment,
            VmState::Committed,
        )?;
    }
    vm.register_fixed(
        space,
        STRINGS_ADDR,
        STRINGS_SIZE,
        PAGE_READWRITE,
        VmKind::Environment,
        VmState::Committed,
    )
}
