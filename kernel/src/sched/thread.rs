//! Kernel thread objects. One process has one or more user threads; each
//! thread owns a user stack, a TEB and a saved user register context.

use crate::arch::syscall::SyscallFrame;
use alloc::vec::Vec;

/// Saved user-mode register context during VEH exception dispatch.
#[derive(Clone, Copy)]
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

/// Life-cycle state of a user thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    /// Currently owns the CPU.
    Running,
    /// Eligible to run; the scheduler may pick it.
    Ready,
    /// Created suspended; only `ResumeThread` can start it.
    Suspended,
    /// Waiting for a handle or a deadline.
    Blocked,
    /// Finished; kept until the process object is destroyed.
    Exited,
}

/// Object a blocked thread waits on. Process and thread targets use stable
/// PIDs/TIDs instead of table indices so a wait survives process-table reaping
/// and can observe a child process's thread (TASK-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitTarget {
    /// Unused slot in the fixed-size target array.
    None,
    /// A process, signaled once all of its threads exited.
    Process(u32),
    /// A thread, signaled once that thread exited.
    Thread { pid: u32, tid: u32 },
    /// Event object in process `pid`'s handle table behind `handle` (the full
    /// generation-tagged handle value, so a reused slot never aliases it).
    Event { pid: u32, handle: usize },
}

/// What a blocked thread is waiting for.
#[derive(Debug, Clone, Copy)]
pub struct WaitObject {
    /// Resolved wait targets. Entries past `target_count` are `None`.
    pub targets: [WaitTarget; 64],
    /// Handle values the targets were resolved from. `NtClose` uses them to
    /// abandon a wait whose handle is closed (close-during-wait semantics).
    pub sources: [usize; 64],
    /// Number of valid entries in `targets`/`sources`.
    pub target_count: usize,
    /// True when waiting on every target requires all to be signaled.
    pub wait_all: bool,
    /// Absolute PIT tick deadline, if the wait is timed.
    pub deadline: Option<u64>,
    /// NTSTATUS written to the thread's frame when the wait ends.
    pub resume_status: i32,
}

/// 512-byte FXSAVE image of a thread's x87/SSE/MMX state. Swapped by the
/// scheduler on every context switch so preemption cannot corrupt another
/// thread's architectural state.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct FxSaveArea([u8; 512]);

impl FxSaveArea {
    /// A fresh area holding the architectural default control words
    /// (x87 CW `0x037F`, MXCSR `0x1F80`) rather than the all-zero image,
    /// which would unmask every x87 exception.
    pub const fn new() -> Self {
        let mut area = [0u8; 512];
        area[0] = 0x7F; // x87 control word 0x037F (little endian)
        area[1] = 0x03;
        area[24] = 0x80; // MXCSR 0x1F80 (little endian)
        area[25] = 0x1F;
        Self(area)
    }

    /// Pointer to the raw area for FXSAVE/FXRSTOR.
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }
}

// FXSAVE writes exactly 512 bytes to a 16-byte aligned area; these hold for
// every build configuration.
const _: () = assert!(core::mem::size_of::<FxSaveArea>() == 512);
const _: () = assert!(core::mem::align_of::<FxSaveArea>() >= 16);

/// One schedulable user thread.
pub struct Thread {
    /// Base scheduling priority in the Windows 0..=31 space (higher runs
    /// first). Defaults to the normal class priority.
    pub priority: i32,
    /// Thread ID, unique within its process. Wait targets and thread handles
    /// refer to a thread by `(pid, id)`.
    pub id: u32,
    pub state: ThreadState,
    /// Saved user-mode register context (also the initial context for new threads).
    pub frame: SyscallFrame,
    pub teb: u64,
    /// Stack base address. Exported for diagnostics; not read within the kernel.
    #[allow(dead_code)]
    pub stack_base: u64,
    /// Stack top address. Exported for diagnostics; not read within the kernel.
    #[allow(dead_code)]
    pub stack_top: u64,
    pub exit_code: u32,
    pub wait: Option<WaitObject>,
    /// Tick when the thread last started running, used for preemption quanta.
    pub last_run: u64,
    /// Per-thread TLS slot values, sized by `NtTlsAlloc`-style allocation.
    pub tls: Vec<Option<usize>>,
    /// Saved x87/SSE state, swapped on every context switch.
    pub fpu: FxSaveArea,
    /// NTSTATUS to place in RAX when the thread is next resumed. A wakeup can
    /// race with the blocking syscall still saving its live frame, so the
    /// status is queued here and applied at load time instead of being written
    /// into the saved frame.
    pub pending_status: Option<i32>,

    /// Saved user context during VEH exception dispatch (None when not
    /// dispatching). Per-thread so a preempted thread's in-flight dispatch
    /// cannot be mistaken for re-entrancy by another thread's fault.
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
}

impl Thread {
    /// Create a new thread object from an already prepared user context.
    pub fn new(
        id: u32,
        frame: SyscallFrame,
        teb: u64,
        stack_base: u64,
        stack_top: u64,
        state: ThreadState,
    ) -> Self {
        Self {
            priority: shakilla_abi::NORMAL_BASE_PRIORITY,
            id,
            state,
            frame,
            teb,
            stack_base,
            stack_top,
            exit_code: 0,
            wait: None,
            last_run: 0,
            tls: Vec::new(),
            fpu: FxSaveArea::new(),
            pending_status: None,
            exception_context: None,
            current_veh_index: 0,
            veh_stack_ptr: 0,
            veh_pointers_va: 0,
        }
    }

    /// True when the thread can be dispatched by the scheduler.
    pub fn is_ready(&self) -> bool {
        self.state == ThreadState::Ready
    }
}
