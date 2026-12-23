//! NT-style syscall dispatch.
//!
//! The syscall entry stub in `arch::syscall` saves the user register frame and
//! calls `dispatch`. Each SSN maps to a handler in a sibling module; handlers
//! receive the current process state (address space, threads, handles and
//! allocations) and validate every user pointer through `user` helpers.
//!
//! Multiprocess: `PROCESSES` holds all processes; `CURRENT_PROCESS_INDEX`
//! selects which one is running. Context switch between processes swaps CR3.

#![allow(unused)] // Constants, functions, and imports for future features

pub mod directory;
pub mod events;
pub mod exceptions;
pub mod files;
pub mod image;
pub mod io;
pub mod memory;
pub mod process;
pub mod processes;
pub mod registry;
pub mod reap;
pub mod threads;
pub mod tls;
pub mod time;
pub mod user;
pub mod waits;

use crate::arch::syscall::SyscallFrame;
use crate::drivers::block::AtaPio;
use crate::fs::{Initramfs, volume::Volume, writable::WritableFs};
use crate::syscalls::registry::Registry;
use crate::loader::LoadedModule;
use crate::memory::paging::AddressSpace;
use crate::sched::thread::{Thread, ThreadState};

pub use crate::win::handles;
use alloc::vec::Vec;
use shakilla_abi::*;
use spin::Mutex;

/// One virtual allocation region owned by the process.
pub struct Allocation {
    pub base: u64,
    pub size: u64,
}

/// A registered vectored exception handler.
pub struct VeHandler {
    /// User-mode address of the handler.
    pub handler: usize,
    /// True when the handler is called before frame-based handlers.
    pub first: bool,
}

/// Saved user-mode register context during exception dispatch.
pub struct SavedUserContext {
    pub rip: u64,
    pub rsp: u64,
    pub rflags: u64,
    pub rax: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rbx: u64,
    pub rbp: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
}

/// Kernel-side state of one process.
pub struct ProcessState {
    pub space: AddressSpace,
    pub allocations: Vec<Allocation>,
    pub modules: Vec<LoadedModule>,
    pub fs: Initramfs,
    pub threads: Vec<Thread>,
    pub current: usize,
    pub next_tid: u32,
    pub handles: Vec<handles::HandleSlot>,
    pub next_teb_index: u64,
    pub next_stack_index: u64,
    pub tls_slots: usize,
    /// Registered vectored exception handlers (LIFO order: first handlers
    /// before last handlers).
    pub veh_handlers: Vec<VeHandler>,
    /// Saved user context during VEH exception dispatch (None when not
    /// dispatching).
    pub exception_context: Option<SavedUserContext>,
    /// Index of the VEH handler currently being dispatched (used by
    /// `NtExceptionComplete` to find the next handler on `CONTINUE_SEARCH`).
    pub current_veh_index: usize,
    /// User stack pointer used for the current VEH call frame (reused on
    /// `CONTINUE_SEARCH` to avoid rebuilding exception info).
    pub veh_stack_ptr: u64,
    /// Address of the `EXCEPTION_POINTERS` structure on the user stack
    /// (reused on `CONTINUE_SEARCH`).
    pub veh_pointers_va: u64,
    /// Writable in-memory filesystem for this process.
    pub writable_fs: WritableFs,
    /// Persistent block-backed volume (owned by the boot process; child
    //  processes see `None`).
    pub volume: Option<Volume<AtaPio>>,
    /// Open files on the persistent volume (indexed by `FileBacking::Volume`).
    pub volume_files: Vec<crate::fs::volume::OpenFile>,
    /// In-memory registry for this process.
    pub registry: Registry,
}

impl ProcessState {
    /// Current thread index.
    /// Exported for potential external use; not called within the kernel crate
    /// (state.current is accessed directly).
    #[allow(dead_code)]
    #[inline]
    pub fn current(&self) -> usize {
        self.current
    }
}

/// One process: PID, exit state, and its full state.
pub struct Process {
    /// Process ID. Stable identity used by process and thread handles; the
    /// table entry may move when earlier zombies are reaped.
    pub pid: u32,
    /// Exit status recorded by the termination path.
    pub exit_code: u32,
    /// True once the address space and per-process objects were released.
    pub resources_released: bool,
    /// Full process state (address space, threads, handles, ...).
    pub state: ProcessState,
}

impl Process {
    /// True when every thread has exited (the process is a zombie until its
    /// last handle and wait reference drops).
    pub fn has_exited(&self) -> bool {
        !self.state.threads.is_empty()
            && self
                .state
                .threads
                .iter()
                .all(|t| t.state == ThreadState::Exited)
    }
}

/// Look up a process index by its stable PID.
pub fn find_process_index(processes: &[Process], pid: u32) -> Option<usize> {
    processes.iter().position(|p| p.pid == pid)
}

/// Outcome of one syscall handler.
pub enum Outcome {
    /// Normal NTSTATUS result written to `frame.rax`.
    Status(i32),
    /// The handler already scheduled another thread; `frame.rax` must not be
    /// overwritten because it belongs to the next thread.
    Scheduled,
    /// The handler already wrote the live `SyscallFrame` (for example the VEH
    /// context restoration); dispatch must not touch `frame.rax`.
    Frame,
}

/// All processes in the system.
static PROCESSES: Mutex<Vec<Process>> = Mutex::new(Vec::new());
/// Index into `PROCESSES` of the currently running process.
static CURRENT_PROCESS_INDEX: Mutex<usize> = Mutex::new(0);
/// Next PID to allocate.
static NEXT_PID: Mutex<u32> = Mutex::new(2); // PID 1 is the initial process

/// Install the first process before entering ring 3.
pub fn install_first(process: Process) {
    let mut guard = PROCESSES.lock();
    guard.push(process);
    *CURRENT_PROCESS_INDEX.lock() = 0;
    *NEXT_PID.lock() = 2;
}

/// Invoke `f` with the current process's mutable state.
pub fn with_current_process<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut Process) -> R,
{
    let mut processes = PROCESSES.lock();
    let idx = *CURRENT_PROCESS_INDEX.lock();
    processes.get_mut(idx).map(|p| f(p))
}
pub fn switch_to_process(index: usize, frame: &mut SyscallFrame) {
    let root = {
        let processes = PROCESSES.lock();
        processes[index].state.space.root
    };
    *CURRENT_PROCESS_INDEX.lock() = index;

    // SAFETY: `root` is the target process's PML4 physical address, validated
    // when the process was created. Switching CR3 is how we change address
    // spaces. User GS will be set by the syscall epilogue via set_next_user_gs.
    unsafe {
        crate::arch::write_cr3(root);
    }
}

/// Handle one syscall frame. Unknown SSNs return `STATUS_NOT_IMPLEMENTED`
/// rather than faulting the kernel.
pub fn dispatch(frame: &mut SyscallFrame) {
    // Poll USB subsystem for port events and interrupt transfer completions.
    // This keeps USB enumeration and HID input polling alive on each syscall.
    crate::usb::usb_poll();

    let mut processes = PROCESSES.lock();
    let mut current_idx = *CURRENT_PROCESS_INDEX.lock();

    // Deliver any frames assembled by `usb_poll` to the running process's
    // writable filesystem and the VGA preview.
    crate::usb::uvc_consumer::consume_pending(&mut processes[current_idx].state.writable_fs);

    let preempt = {
        let state = &mut processes[current_idx].state;
        crate::sched::should_preempt(state)
    };

    let outcome = match frame.rax as u32 {
        SSN_NT_TERMINATE_PROCESS => {
            process::terminate_process(&mut processes, current_idx, frame)
        }
        SSN_NT_TERMINATE_PROCESS_EX => {
            processes::terminate_process_ex(&mut processes, current_idx, frame)
        }
        SSN_NT_WRITE_FILE => {
            let state = &mut processes[current_idx].state;
            io::write_file(state, frame)
        }
        SSN_NT_READ_FILE => {
            let state = &mut processes[current_idx].state;
            io::read_file(state, frame)
        }
        SSN_NT_CLOSE => {
            let state = &mut processes[current_idx].state;
            io::close_handle(state, frame)
        }
        SSN_NT_ALLOCATE_VIRTUAL_MEMORY => {
            let state = &mut processes[current_idx].state;
            memory::allocate_virtual_memory(state, frame)
        }
        SSN_NT_FREE_VIRTUAL_MEMORY => {
            let state = &mut processes[current_idx].state;
            memory::free_virtual_memory(state, frame)
        }
        SSN_NT_DELAY_EXECUTION => {
            let state = &mut processes[current_idx].state;
            time::delay_execution(state, frame)
        }
        SSN_NT_QUERY_PERFORMANCE_COUNTER => {
            let state = &mut processes[current_idx].state;
            time::query_performance_counter(state, frame)
        }
        SSN_NT_CREATE_THREAD => {
            let pid = processes[current_idx].pid;
            let state = &mut processes[current_idx].state;
            threads::create_thread(state, frame, pid)
        }
        SSN_NT_EXIT_THREAD => {
            threads::exit_thread(&mut processes, current_idx, frame)
        }
        SSN_NT_WAIT_FOR_SINGLE_OBJECT => {
            waits::wait_for_single_object(&mut processes, current_idx, frame)
        }
        SSN_NT_YIELD_EXECUTION => {
            let state = &mut processes[current_idx].state;
            threads::yield_execution(state, frame)
        }
        SSN_NT_CREATE_FILE => {
            let state = &mut processes[current_idx].state;
            files::create_file(state, frame)
        }
        SSN_NT_QUERY_INFORMATION_FILE => {
            let state = &mut processes[current_idx].state;
            files::query_information_file(state, frame)
        }
        SSN_NT_TLS => {
            let state = &mut processes[current_idx].state;
            tls::tls(state, frame)
        }
        SSN_NT_CREATE_EVENT => {
            let state = &mut processes[current_idx].state;
            events::create_event(state, frame)
        }
        SSN_NT_SET_EVENT => {
            events::set_event(&mut processes, current_idx, frame)
        }
        SSN_NT_RESET_EVENT => {
            let state = &mut processes[current_idx].state;
            events::reset_event(state, frame)
        }
        SSN_NT_RESUME_THREAD => {
            threads::resume_thread(&mut processes, current_idx, frame)
        }
        SSN_NT_WAIT_FOR_MULTIPLE_OBJECTS => {
            waits::wait_for_multiple_objects(&mut processes, current_idx, frame)
        }
        SSN_NT_ADD_VECTORED_EXCEPTION_HANDLER => {
            let state = &mut processes[current_idx].state;
            exceptions::add_vectored_exception_handler(state, frame)
        }
        SSN_NT_REMOVE_VECTORED_EXCEPTION_HANDLER => {
            let state = &mut processes[current_idx].state;
            exceptions::remove_vectored_exception_handler(state, frame)
        }
        SSN_NT_EXCEPTION_COMPLETE => {
            let state = &mut processes[current_idx].state;
            exceptions::exception_complete(state, frame)
        }
        SSN_NT_CREATE_PROCESS => {
            processes::create_process(&mut processes, current_idx, frame)
        }
        SSN_NT_QUERY_DIRECTORY_FILE => {
            let state = &mut processes[current_idx].state;
            directory::query_directory_file(state, frame)
        }
        SSN_NT_CREATE_KEY => {
            let state = &mut processes[current_idx].state;
            registry::create_key(state, frame)
        }
        SSN_NT_SET_VALUE_KEY => {
            let state = &mut processes[current_idx].state;
            registry::set_value_key(state, frame)
        }
        SSN_NT_QUERY_VALUE_KEY => {
            let state = &mut processes[current_idx].state;
            registry::query_value_key(state, frame)
        }
        unknown => {
            crate::kprintln!("[syscall] unimplemented SSN {:#x}", unknown);
            Outcome::Status(STATUS_NOT_IMPLEMENTED)
        }
    };

    match outcome {
        Outcome::Status(status) => {
            // Windows x64 syscall contract: the NTSTATUS returns in RAX. The
            // live frame is what the syscall entry stub pops into the user
            // registers, so the status must be written there; mirroring it
            // into the thread's saved frame keeps the value intact when a
            // preemption right after this syscall schedules another thread
            // (schedule() re-saves the live frame).
            frame.rax = status as u32 as u64;
            let state = &mut processes[current_idx].state;
            state.threads[state.current].frame.rax = frame.rax;
            if preempt && crate::sched::has_other_ready(state) {
                if let Some(root) =
                    crate::sched::schedule(&mut *processes, &mut current_idx, frame)
                {
                    unsafe {
                        crate::arch::write_cr3(root);
                    }
                }
            }
        }
        Outcome::Scheduled => {
            if let Some(root) =
                crate::sched::schedule(&mut *processes, &mut current_idx, frame)
            {
                unsafe {
                    crate::arch::write_cr3(root);
                }
            }
        }
        // The handler already wrote the live frame (VEH context restoration);
        // `frame.rax` holds the restored user RAX and must not be replaced by
        // a status value.
        Outcome::Frame => {}
    }

    // Release exited processes and drop unreferenced zombies. This runs after
    // the scheduler wrote the next CR3, so an exited process's address space
    // is never torn down while it is still loaded (TASK-06).
    crate::syscalls::reap::finish_syscall(&mut processes, &mut current_idx);

    // schedule() selects the next running thread/process through the local
    // index; persist it so the next syscall entry runs against the same
    // process. Without this, a cross-process switch (K3) would leave the
    // global index stale and the following syscall would operate on the
    // wrong process state. The CR3 itself is written by the arms above when
    // schedule() reports a process change (Some(root)).
    *CURRENT_PROCESS_INDEX.lock() = current_idx;
}
