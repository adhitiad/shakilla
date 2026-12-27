//! NT-style syscall dispatch.
//!
//! The syscall entry stub in `arch::syscall` saves the user register frame and
//! calls `dispatch`. Each SSN maps to a handler in a sibling module; handlers
//! receive the current process state (address space, threads, handles and
//! allocations) and validate every user pointer through `user` helpers.
//!
//! Multiprocess: `PROCESSES` holds all processes; `CURRENT_PROCESS_INDEX`
//! selects which one is running. Context switch between processes swaps CR3.

pub mod directory;
pub mod events;
pub mod exceptions;
pub mod files;
pub mod image;
pub mod io;
pub mod memory;
pub mod preempt;
pub mod process;
pub mod processes;
pub mod registry;
pub mod reap;
pub mod socket;
pub mod threads;
pub mod tls;
pub mod time;
pub mod thread_setup;
pub mod user;
pub mod waits;

use crate::arch::syscall::SyscallFrame;
use crate::arch::MAX_CPUS;
use crate::drivers::block::AnyBlock;
use crate::fs::{Initramfs, volume::Volume, writable::WritableFs};
use crate::syscalls::registry::Registry;
use crate::loader::LoadedModule;
use crate::memory::paging::AddressSpace;
use crate::sched::thread::{Thread, ThreadState};

pub use crate::win::handles;
use crate::memory::vm::VmList;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};
use shakilla_abi::*;
use spin::Mutex;

/// A registered vectored exception handler.
pub struct VeHandler {
    /// User-mode address of the handler.
    pub handler: usize,
    /// True when the handler is called before frame-based handlers.
    pub first: bool,
}

/// Kernel-side state of one process.
pub struct ProcessState {
    pub space: AddressSpace,
    /// Virtual-memory areas of this address space: allocator regions plus the
    /// fixed kernel-created mappings (TASK-14).
    pub vm: VmList,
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
    /// Writable in-memory filesystem for this process.
    pub writable_fs: WritableFs,
    /// Persistent block-backed volume (owned by the boot process; child
    //  processes see `None`).
    pub volume: Option<Volume<AnyBlock>>,
    /// Open files on the persistent volume (indexed by `FileBacking::Volume`).
    /// Freed slots are `None` so closed handles release their slot instead of
    /// leaking it (audit finding 15).
    pub volume_files: Vec<Option<crate::fs::volume::OpenFile>>,
    /// In-memory registry for this process.
    pub registry: Registry,
    /// CPU currently running this process, if any. A process runs on at most
    /// one CPU at a time, so `current` always names that CPU's thread.
    pub owner: Option<usize>,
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
        self.state.threads.iter().all(|t| t.state == ThreadState::Exited)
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
/// Index into `PROCESSES` of the process running on each logical CPU. Each
/// CPU only writes its own slot; the process table lock serializes the rest.
static CURRENT_PROCESS: [AtomicUsize; MAX_CPUS] = [const { AtomicUsize::new(0) }; MAX_CPUS];
/// Next PID to allocate.
static NEXT_PID: Mutex<u32> = Mutex::new(2); // PID 1 is the initial process

/// Acquire the process table lock from a syscall path.
///
/// Call only from non-IRQ syscall/boot contexts. IRQs stay enabled while
/// spinning and while the lock is held so BSP IRQ0 ticks keep advancing;
/// timer/IPI handlers only     ry_lock PROCESSES. Never block/sleep while
/// holding it.
pub fn lock_processes() -> spin::MutexGuard<'static, Vec<Process>> {
    // SAFETY: enabling IF keeps the PIT tick alive while we wait/hold the lock.
    // Timer/IPI handlers never block on PROCESSES (try_lock only).
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack));
    }
    loop {
        if let Some(guard) = PROCESSES.try_lock() {
            return guard;
        }
        core::hint::spin_loop();
    }
}

/// Install the first process before entering ring 3.
pub fn install_first(mut process: Process) {
    // The BSP runs this process immediately; ownership keeps an idle AP from
    // starting it in the window before the BSP enters ring 3.
    process.state.owner = Some(0);
    let mut guard = PROCESSES.lock();
    guard.push(process);
    CURRENT_PROCESS[0].store(0, Ordering::Relaxed);
    *NEXT_PID.lock() = 2;
}

/// Invoke `f` with the current process's mutable state.
pub fn with_current_process<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut Process) -> R,
{
    let cpu = crate::arch::apic::current_cpu();
    let mut processes = lock_processes();
    let idx = CURRENT_PROCESS[cpu].load(Ordering::Relaxed);
    processes.get_mut(idx).map(f)
}

/// Fix per-CPU process-table indices after `processes.remove(reaped)`.
///
/// Deleting a table entry shifts every later slot down by one. Any other CPU
/// whose `CURRENT_PROCESS` slot names a process above the removed index would
/// otherwise dispatch against the wrong process (or index out of bounds).
pub(crate) fn fixup_process_indices(reaped: usize) {
    for cpu in 0..MAX_CPUS {
        let slot = CURRENT_PROCESS[cpu].load(Ordering::Relaxed);
        if slot > reaped {
            CURRENT_PROCESS[cpu].store(slot - 1, Ordering::Relaxed);
        }
    }
}

/// Handle one syscall frame. Unknown SSNs return `STATUS_NOT_IMPLEMENTED`
/// rather than faulting the kernel.
pub fn dispatch(frame: &mut SyscallFrame) {
    // Syscall entry runs with GS on this CPU's per-CPU area (after swapgs).
    // Deferred driver work runs here: this context has interrupts disabled
    // (FMASK clears IF), which is the contract of `drain_deferred`.
    crate::drivers::framework::irq::drain_deferred();
    let cpu = crate::arch::syscall::cpu_index();

    // Poll USB for port events and interrupt transfer completions outside the
    // process table lock so a slow USB/UVT transfer doesn't stall every other
    // CPU's syscall. USB state is internally synchronized, so polling outside
    // the process lock is safe.
    crate::usb::usb_poll();

    // Decode/encode/draw outside the process-table lock; only the small FS
    // write below takes that lock (audit #40).
    let prepared_uvc = crate::usb::uvc_consumer::prepare_pending();
    let mut processes = lock_processes();
    let mut current_idx = CURRENT_PROCESS[cpu].load(Ordering::Relaxed);
    if let Some(prepared) = prepared_uvc {
        crate::usb::uvc_consumer::commit_pending(
            &mut processes[current_idx].state.writable_fs,
            prepared,
        );
    }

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
            if frame.r10 == HANDLE_STDIN as u64 {
                // Stdin may block waiting for COM2 input. Release the process
                // table lock while waiting so other CPUs can still dispatch;
                // keep the process owned by this CPU so it cannot be reaped or
                // scheduled elsewhere.
                let pid = processes[current_idx].pid;
                let (status, guard, idx) =
                    io::read_stdin_blocking(processes, current_idx, frame);
                processes = guard;
                current_idx = find_process_index(&processes, pid).unwrap_or(idx);
                status
            } else {
                let state = &mut processes[current_idx].state;
                io::read_file(state, frame)
            }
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
        SSN_NT_SET_THREAD_PRIORITY => {
            threads::set_thread_priority(&mut processes, current_idx, frame)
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
            exceptions::exception_complete(&mut processes, current_idx, frame)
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
        SSN_NT_CREATE_SOCKET => {
            let state = &mut processes[current_idx].state;
            socket::create_socket(state, frame)
        }
        SSN_NT_BIND_SOCKET => {
            let state = &mut processes[current_idx].state;
            socket::bind_socket(state, frame)
        }
        SSN_NT_LISTEN_SOCKET => {
            let state = &mut processes[current_idx].state;
            socket::listen_socket(state, frame)
        }
        SSN_NT_CONNECT_SOCKET => {
            let state = &mut processes[current_idx].state;
            socket::connect_socket(state, frame)
        }
        SSN_NT_SEND => {
            let state = &mut processes[current_idx].state;
            socket::send(state, frame)
        }
        SSN_NT_RECEIVE => {
            let state = &mut processes[current_idx].state;
            socket::receive(state, frame)
        }
        SSN_NT_CLOSE_SOCKET => {
            let state = &mut processes[current_idx].state;
            socket::close_socket(state, frame)
        }
        unknown => {
            crate::kprintln!("[syscall] unimplemented SSN {:#x}", unknown);
            Outcome::Status(STATUS_NOT_IMPLEMENTED)
        }
    };

    let mut idle = false;
    // PML4 root to resume through iretq when schedule() switched threads.
    // SYSRET would clobber the resumed thread's RCX/R11 (see
    // `arch::smp::resume_user_frame`).
    let mut resume: Option<u64> = None;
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
            if crate::sched::should_preempt(state) {
                match crate::sched::schedule(&mut processes, &mut current_idx, frame, cpu) {
                    crate::sched::ScheduleResult::Switched(root) => {
                        // SAFETY: `root` is the target process's PML4 root and
                        // the kernel is mapped in every address space.
                        unsafe { crate::arch::write_cr3(root) };
                        resume = Some(root);
                    }
                    crate::sched::ScheduleResult::Idle => idle = true,
                    crate::sched::ScheduleResult::Same => {
                        resume = Some(crate::arch::read_cr3());
                    }
                }
            }
        }
        Outcome::Scheduled => {
            match crate::sched::schedule(&mut processes, &mut current_idx, frame, cpu) {
                crate::sched::ScheduleResult::Switched(root) => {
                    // SAFETY: as in the Status arm.
                    unsafe { crate::arch::write_cr3(root) };
                    resume = Some(root);
                }
                crate::sched::ScheduleResult::Idle => idle = true,
                crate::sched::ScheduleResult::Same => {
                    resume = Some(crate::arch::read_cr3());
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
    // index; persist it so the next syscall entry on this CPU runs against
    // the same process. The CR3 itself is written by the arms above when
    // schedule() reports a process change (Switched(root)).
    CURRENT_PROCESS[cpu].store(current_idx, Ordering::Relaxed);

    if idle {
        // Nothing to run on this CPU right now. The process table lock must
        // be released before halting, and the syscall stack is abandoned on
        // purpose: the next syscall entry restarts from its top.
        drop(processes);
        crate::arch::smp::idle_this_cpu(cpu);
    }

    if let Some(root) = resume {
        // A different thread was scheduled: resume it through iretq so its
        // full register context (including RCX/R11) is restored. The syscall
        // stack is abandoned on purpose; the next entry restarts from its top.
        let state = &processes[current_idx].state;
        let teb = state.threads[state.current].teb;
        drop(processes);
        crate::arch::smp::resume_user_frame(root, frame, cpu, teb);
    }
}
