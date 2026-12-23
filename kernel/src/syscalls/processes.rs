//! Process creation and cross-process termination (TASK-06).
//!
//! `NtCreateProcess` loads a PE named by a validated UTF-16 image path into a
//! fresh address space and creates its main thread. A NULL image path selects
//! the documented default `Apps/child.exe`. The caller receives a process
//! handle and (when requested) a thread handle to the child's main thread in
//! its own handle table (TASK-06).

use super::{NEXT_PID, Outcome, Process, ProcessState, handles as ht, image, user};
use crate::arch::syscall::SyscallFrame;
use crate::fs::writable::WritableFs;
use crate::loader::{self, LoadedModule};
use crate::memory::paging::{ADDR_MASK, AddressSpace};
use crate::memory::teardown;
use crate::memory::vm::VmList;
use crate::sched::thread::{Thread, ThreadState};
use crate::syscalls::registry::Registry;
use crate::win::environment;
use alloc::vec::Vec;
use shakilla_abi::*;

/// Maximum number of processes in the system table. Each entry carries a
/// full address space, handle table and an initramfs clone, so the cap
/// bounds kernel heap growth from a single misbehaving process (TASK-05
/// resource limit).
const MAX_PROCESSES: usize = 64;

// ---------------------------------------------------------------------------
// NtCreateProcess
// ---------------------------------------------------------------------------

/// `NtCreateProcess(PHANDLE ProcessHandle, PCWSTR ImagePath, ULONG Flags,
///                 PULONG ProcessId, PHANDLE ThreadHandle)`
///
/// Validates every pointer, the image path contract and the flags before any
/// kernel state changes. Failures after the address space is allocated
/// destroy it, and failures after the handle table entries are installed
/// remove both handles, so a failed call leaves no orphan resources.
pub fn create_process(
    processes: &mut Vec<Process>,
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let handle_ptr = frame.r10;
    let image_path_ptr = frame.rdx;
    let creation_flags = frame.r8 as u32;
    let pid_ptr = frame.r9 as *mut u32;

    // Validate all output pointers before allocating anything.
    if let Err(status) = user::check_range(
        &processes[current_idx].state.space,
        handle_ptr,
        8,
        true,
    ) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(
        &processes[current_idx].state.space,
        pid_ptr as u64,
        4,
        true,
    ) {
        return Outcome::Status(status);
    }
    let thread_handle_ptr = match user::stack_arg(
        &processes[current_idx].state.space,
        frame,
        5,
    ) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    if thread_handle_ptr != 0 {
        if let Err(status) = user::check_range(
            &processes[current_idx].state.space,
            thread_handle_ptr,
            8,
            true,
        ) {
            return Outcome::Status(status);
        }
    }

    if creation_flags & !CREATE_PROCESS_SUSPENDED != 0 {
        return Outcome::Status(STATUS_NOT_SUPPORTED);
    }
    if processes.len() >= MAX_PROCESSES {
        return Outcome::Status(STATUS_NO_MEMORY);
    }

    // Resolve the image path (user-memory reads included) before any
    // allocation, then read the system DLLs from the caller's initramfs.
    let (image_name, image_data) = {
        let process = &processes[current_idx];
        match image::resolve(&process.state.space, &process.state.fs, image_path_ptr) {
            Ok(value) => value,
            Err(status) => return Outcome::Status(status),
        }
    };
    let (ntdll_data, kernel32_data) = {
        let fs = &processes[current_idx].state.fs;
        let ntdll = match fs.find("System32/ntdll.dll") {
            Some(data) => data,
            None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
        };
        let kernel32 = match fs.find("System32/kernel32.dll") {
            Some(data) => data,
            None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
        };
        (ntdll, kernel32)
    };

    // Create a new address space sharing kernel supervisor mappings.
    let kernel_root = crate::arch::read_cr3() & ADDR_MASK;
    let space = match AddressSpace::new(kernel_root) {
        Some(space) => space,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    let mut vm = VmList::new();
    let mut modules: Vec<LoadedModule> = Vec::new();
    for (data, name) in [(ntdll_data, "ntdll.dll"), (kernel32_data, "kernel32.dll")] {
        match loader::load_image(&space, data, name, &mut modules) {
            Ok(image) => {
                if loader::register_image_region(&mut vm, &space, &image).is_err() {
                    teardown::destroy_space(&space);
                    return Outcome::Status(STATUS_NO_MEMORY);
                }
            }
            Err(_) => {
                teardown::destroy_space(&space);
                return Outcome::Status(STATUS_INVALID_PARAMETER);
            }
        }
    }
    let image = match loader::load_image(&space, image_data, &image_name, &mut modules) {
        Ok(image) => image,
        Err(_) => {
            teardown::destroy_space(&space);
            return Outcome::Status(STATUS_INVALID_PARAMETER);
        }
    };
    if image.entry == 0 {
        teardown::destroy_space(&space);
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if loader::register_image_region(&mut vm, &space, &image).is_err() {
        teardown::destroy_space(&space);
        return Outcome::Status(STATUS_NO_MEMORY);
    }

    // Allocate the PID. The process table is never indexed by handle values;
    // PID is the stable identity used by handles and wait targets.
    let pid = {
        let mut next = NEXT_PID.lock();
        let allocated = *next;
        *next = next.saturating_add(1);
        allocated
    };

    // SAFETY: `SyscallFrame` is a plain register snapshot; zero is a valid
    // initial context because the entry point and stack are filled in below.
    let mut main_thread_frame: SyscallFrame = unsafe { core::mem::zeroed() };
    main_thread_frame.rip = image.entry;
    main_thread_frame.user_rsp = environment::STACK_TOP - 8;
    main_thread_frame.rflags = 0x202;

    let env = match environment::setup_process(
        &space,
        image.base,
        &image_name,
        &image_name,
        pid as u64,
        1,
    ) {
        Ok(env) => env,
        Err(_) => {
            teardown::destroy_space(&space);
            return Outcome::Status(STATUS_NO_MEMORY);
        }
    };
    if environment::register_regions(&mut vm, &space).is_err() {
        teardown::destroy_space(&space);
        return Outcome::Status(STATUS_NO_MEMORY);
    }
    main_thread_frame.user_rsp = env.initial_rsp;
    drop(env);

    // Run the child's TLS callbacks (DLL_PROCESS_ATTACH) before its entry
    // point, like the boot path: `setup_tls_callbacks` rewrites the saved
    // frame so the main thread enters the callback chain first and the
    // last callback returns to the entry point. Images without a TLS
    // directory keep their original entry frame.
    if let Err(error) = loader::tls::setup_tls_callbacks(
        &space,
        &mut main_thread_frame,
        &modules,
        DLL_PROCESS_ATTACH,
    ) {
        crate::kprintln!("[loader] TLS callback setup failed: {}", error);
        teardown::destroy_space(&space);
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    let initial_thread_state = if creation_flags & CREATE_PROCESS_SUSPENDED != 0 {
        ThreadState::Suspended
    } else {
        ThreadState::Ready
    };
    let main_thread = Thread::new(
        1,
        main_thread_frame,
        environment::TEB_ADDR,
        environment::STACK_BASE,
        environment::STACK_TOP,
        initial_thread_state,
    );

    // Install the parent's handles. Both belong to the caller's table (TASK-06).
    // The process handle is installed before the next allocation so a
    // reserved but still empty slot is never handed out twice.
    let process_handle = match ht::allocate(&mut processes[current_idx].state.handles) {
        Some(handle) => handle,
        None => {
            teardown::destroy_space(&space);
            return Outcome::Status(STATUS_NO_MEMORY);
        }
    };
    if !ht::set(
        &mut processes[current_idx].state.handles,
        process_handle,
        ht::Handle::Process(pid),
    ) {
        teardown::destroy_space(&space);
        return Outcome::Status(STATUS_NO_MEMORY);
    }
    let thread_handle = if thread_handle_ptr != 0 {
        match ht::allocate(&mut processes[current_idx].state.handles) {
            Some(handle) => Some(handle),
            None => {
                ht::remove(&mut processes[current_idx].state.handles, process_handle);
                teardown::destroy_space(&space);
                return Outcome::Status(STATUS_NO_MEMORY);
            }
        }
    } else {
        None
    };
    if let Some(handle) = thread_handle {
        if !ht::set(
            &mut processes[current_idx].state.handles,
            handle,
            ht::Handle::Thread { pid, tid: 1 },
        ) {
            ht::remove(&mut processes[current_idx].state.handles, process_handle);
            teardown::destroy_space(&space);
            return Outcome::Status(STATUS_NO_MEMORY);
        }
    }

    // Publish the outputs. A write failure removes both handles and destroys
    // the address space; the process is not yet in the table.
    let write_result = {
        let cur_space = &processes[current_idx].state.space;
        user::write_u64(cur_space, handle_ptr, process_handle as u64).and_then(|()| {
            user::write_u32(cur_space, pid_ptr as u64, pid)?;
            if let Some(handle) = thread_handle {
                user::write_u64(cur_space, thread_handle_ptr, handle as u64)?;
            }
            Ok(())
        })
    };
    if let Err(status) = write_result {
        ht::remove(&mut processes[current_idx].state.handles, process_handle);
        if let Some(handle) = thread_handle {
            ht::remove(&mut processes[current_idx].state.handles, handle);
        }
        teardown::destroy_space(&space);
        return Outcome::Status(status);
    }

    let fs = processes[current_idx].state.fs.clone();
    processes.push(Process {
        pid,
        exit_code: 0,
        resources_released: false,
        state: ProcessState {
            space,
            vm,
            modules,
            fs,
            threads: Vec::from([main_thread]),
            current: 0,
            next_tid: 2,
            handles: Vec::new(),
            next_teb_index: 0,
            next_stack_index: 0,
            tls_slots: 0,
            veh_handlers: Vec::new(),
            exception_context: None,
            current_veh_index: 0,
            veh_stack_ptr: 0,
            veh_pointers_va: 0,
            writable_fs: WritableFs::new(),
            volume: None,
            volume_files: Vec::new(),
            registry: Registry::new(),
            owner: None,
        },
    });

    Outcome::Status(STATUS_SUCCESS)
}

// ---------------------------------------------------------------------------
// NtTerminateProcessEx
// ---------------------------------------------------------------------------

/// `NtTerminateProcessEx(HANDLE ProcessHandle, UINT ExitStatus)`
///
/// Resolves the handle to a stable PID in the caller's handle table, records
/// the exit status and ends every thread of the target. Waiters (single- and
/// multi-object, including process handles) wake system-wide. The zombie's
/// resources are released by `reap::finish_syscall` after the next CR3 switch
/// when the target is not the caller.
pub fn terminate_process_ex(
    processes: &mut Vec<Process>,
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let process_handle = frame.r10 as usize;
    let exit_status = frame.rdx as u32;

    let pid = match ht::get(&processes[current_idx].state.handles, process_handle) {
        Some(ht::Handle::Process(pid)) => *pid,
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    };
    let Some(target_idx) = super::find_process_index(processes, pid) else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };

    if target_idx == current_idx {
        return crate::syscalls::process::terminate_current_process(
            processes, current_idx, exit_status,
        );
    }
    {
        let target = &mut processes[target_idx];
        if target.has_exited() {
            return Outcome::Status(STATUS_SUCCESS);
        }
        target.exit_code = exit_status;
        for thread in &mut target.state.threads {
            thread.state = ThreadState::Exited;
            thread.wait = None;
        }
    }
    crate::sched::wake::wake_waiters(processes);
    Outcome::Status(STATUS_SUCCESS)
}
