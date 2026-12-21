//! Process creation and cross-process termination.
//!
//! MVP: `NtCreateProcess` loads a PE from the initramfs (hardcoded
//! `Apps/child.exe` for now) into a new address space and creates its main
//! thread. `NtTerminateProcessEx` terminates a process by handle.

use super::{CURRENT_PROCESS_INDEX, NEXT_PID, Outcome, PROCESSES, Process, ProcessState};
use crate::arch::syscall::SyscallFrame;
use crate::fs::writable::WritableFs;
use crate::loader::{self, LoadedModule};
use crate::memory::paging::{AddressSpace, ADDR_MASK, PAGE_NX, PAGE_USER, PAGE_WRITABLE};
use crate::sched::thread::{Thread, ThreadState};
use crate::syscalls::registry::Registry;
use crate::syscalls::user;
use crate::syscalls::handles as ht;
use crate::win::environment;
use shakilla_abi::*;
use alloc::vec::Vec;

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
/// MVP: ignores `ImagePath` and always loads `Apps/child.exe` from the
/// initramfs. Creates a new address space, loads the PE, creates the main
/// thread in Ready (or Suspended) state, and returns a process handle in the
/// caller's handle table.
pub fn create_process(
    processes: &mut Vec<Process>,
    frame: &SyscallFrame,
) -> Outcome {
    let handle_ptr = frame.r10;
    let _image_path_ptr = frame.rdx as *mut u16; // MVP: ignored
    let creation_flags = frame.r8 as u32;
    let pid_ptr = frame.r9 as *mut u32;

    // Current process index (used to borrow its address space for user I/O).
    let current_idx = *CURRENT_PROCESS_INDEX.lock();

    // TASK-05: validate every output pointer before any kernel state
    // changes, so a bad caller buffer fails before a process is created.
    if let Err(status) =
        user::check_range(&processes[current_idx].state.space, handle_ptr, 8, true)
    {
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
        Ok(v) => v,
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

    // Read initramfs image (drop the immutable borrow before mutable access).
    let image_name = "Apps/child.exe";
    let image_data: &'static [u8] = match processes[current_idx].state.fs.find(image_name) {
        Some(d) => d,
        None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
    };

    // Create new address space sharing kernel supervisor mappings.
    let kernel_root = crate::arch::read_cr3() & ADDR_MASK;
    let space = match AddressSpace::new(kernel_root) {
        Some(s) => s,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };

    // Load system DLLs into the child's address space (like process::start does).
    let ntdll_data = match processes[current_idx].state.fs.find("System32/ntdll.dll") {
        Some(d) => d,
        None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
    };
    let kernel32_data = match processes[current_idx].state.fs.find("System32/kernel32.dll") {
        Some(d) => d,
        None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
    };
    let mut modules: Vec<LoadedModule> = Vec::new();
    let _ntdll = match loader::load_image(&space, ntdll_data, "ntdll.dll", &mut modules) {
        Ok(img) => img,
        Err(_) => return Outcome::Status(STATUS_INVALID_PARAMETER),
    };
    let _kernel32 = match loader::load_image(&space, kernel32_data, "kernel32.dll", &mut modules) {
        Ok(img) => img,
        Err(_) => return Outcome::Status(STATUS_INVALID_PARAMETER),
    };

    // Load the child PE image.
    let image = match loader::load_image(&space, &image_data, image_name, &mut modules) {
        Ok(img) => img,
        Err(_) => return Outcome::Status(STATUS_INVALID_PARAMETER),
    };
    if image.entry == 0 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }

    // Allocate PID.
    let pid = {
        let mut next = NEXT_PID.lock();
        let p = *next;
        *next = next.saturating_add(1);
        p
    };

    // Allocate process handle in the current process's table.
    let process_handle_value =
        match ht::allocate(&mut processes[current_idx].state.handles) {
            Some(handle) => handle,
            None => return Outcome::Status(STATUS_NO_MEMORY),
        };
    processes[current_idx].state.handles[process_handle_value - 0x200] =
        Some(ht::Handle::Process(processes.len()));

    // Build the new process's main thread.
    let mut main_thread_frame: SyscallFrame = unsafe { core::mem::zeroed() };
    main_thread_frame.rip = image.entry;
    main_thread_frame.user_rsp = environment::STACK_TOP - 8;
    main_thread_frame.rflags = 0x202;

    // Set up user-mode environment (TEB, PEB, process parameters).
    let env = match environment::setup_process(
        &space,
        image.base,
        image_name,
        image_name,
        pid as u64,
        1,
    ) {
        Ok(e) => e,
        Err(_) => return Outcome::Status(STATUS_NO_MEMORY),
    };
    main_thread_frame.user_rsp = env.initial_rsp;
    drop(env);

    // Allocate thread handle in new process's table.
    let mut new_handles: Vec<Option<ht::Handle>> = Vec::new();
    let new_thread_handle = match ht::allocate(&mut new_handles) {
        Some(handle) => handle,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };

    let mut main_thread = Thread::new(
        1,
        main_thread_frame,
        environment::TEB_ADDR,
        environment::STACK_BASE,
        environment::STACK_TOP,
        if creation_flags & CREATE_PROCESS_SUSPENDED != 0 {
            ThreadState::Suspended
        } else {
            ThreadState::Ready
        },
    );
    main_thread.handle = Some(new_thread_handle);
    new_handles[new_thread_handle - 0x200] = Some(ht::Handle::Thread(0));

    let new_process = Process {
        handle: process_handle_value,
        pid,
        state: ProcessState {
            space,
            allocations: Vec::new(),
            modules,
            fs: processes[current_idx].state.fs.clone(),
            threads: Vec::from([main_thread]),
            current: 0,
            next_tid: 2,
            handles: new_handles,
            next_handle: new_thread_handle + 1,
            next_teb_index: 0,
            next_stack_index: 0,
            tls_slots: 0,
            veh_handlers: Vec::new(),
            exception_context: None,
            current_veh_index: 0,
            veh_stack_ptr: 0,
            veh_pointers_va: 0,
            writable_fs: WritableFs::new(),
            registry: Registry::new(),
        },
    };
    processes.push(new_process);

    // Write outputs to caller's user memory. The pointers were validated up
    // front; a failure here can only happen under a concurrent mapping
    // change. The new process is then made inert (its threads never run) and
    // the caller's handle entry removed; the process object stays in the
    // table until process cleanup lands (TASK-06).
    let cur_space = &processes[current_idx].state.space;
    if let Err(status) =
        user::write_u64(cur_space, handle_ptr, process_handle_value as u64)
    {
        abandon_new_process(processes, current_idx, process_handle_value);
        return Outcome::Status(status);
    }
    if let Err(status) = user::write_u32(cur_space, pid_ptr as u64, pid) {
        abandon_new_process(processes, current_idx, process_handle_value);
        return Outcome::Status(status);
    }
    if thread_handle_ptr != 0 {
        if let Err(status) =
            user::write_u64(cur_space, thread_handle_ptr, new_thread_handle as u64)
        {
            abandon_new_process(processes, current_idx, process_handle_value);
            return Outcome::Status(status);
        }
    }

    Outcome::Status(STATUS_SUCCESS)
}

/// Make a freshly created process inert after a failed output write: its
/// threads can never run again and the caller's handle entry is removed.
/// The process object remains in the table (cleanup is TASK-06).
fn abandon_new_process(
    processes: &mut Vec<Process>,
    current_idx: usize,
    process_handle: usize,
) {
    let new_idx = processes.len() - 1;
    for thread in &mut processes[new_idx].state.threads {
        thread.state = ThreadState::Exited;
    }
    ht::remove(&mut processes[current_idx].state.handles, process_handle);
}

// ---------------------------------------------------------------------------
// NtTerminateProcessEx
// ---------------------------------------------------------------------------

/// `NtTerminateProcessEx(HANDLE ProcessHandle, UINT ExitStatus)`
pub fn terminate_process_ex(
    processes: &mut Vec<Process>,
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let process_handle = frame.r10 as usize;
    let exit_status = frame.rdx as u32;

    // TASK-05: the target must be named through the caller's own handle
    // table. Scanning all processes by handle value would let any `0x200+`
    // value terminate any process.
    let target_idx = {
        let current = &processes[current_idx];
        match ht::get(&current.state.handles, process_handle) {
            Some(ht::Handle::Process(index)) => processes
                .get(*index)
                .filter(|p| p.handle == process_handle)
                .map(|_| *index),
            _ => None,
        }
    };
    let Some(target_idx) = target_idx else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };

    // Mark all threads in target process as Exited.
    {
        let target = &mut processes[target_idx];
        for thread in &mut target.state.threads {
            thread.state = ThreadState::Exited;
        }
    }

    // If terminating current process, switch to another runnable process.
    if target_idx == current_idx {
        let next_idx = processes
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != current_idx)
            .find(|(_, p)| p.state.threads.iter().any(|t| t.is_ready()))
            .map(|(i, _)| i);

        match next_idx {
            Some(idx) => {
                *CURRENT_PROCESS_INDEX.lock() = idx;
                Outcome::Scheduled
            }
            None => {
                // No other runnable process: this diverges (ends the run).
                crate::syscalls::process::exit_process(exit_status)
            }
        }
    } else {
        Outcome::Status(STATUS_SUCCESS)
    }
}
