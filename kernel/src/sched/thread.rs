//! Kernel thread objects. One process has one or more user threads; each
//! thread owns a user stack, a TEB and a saved user register context.

use crate::arch::syscall::SyscallFrame;
use alloc::vec::Vec;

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

/// One schedulable user thread.
pub struct Thread {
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
        }
    }

    /// True when the thread can be dispatched by the scheduler.
    pub fn is_ready(&self) -> bool {
        self.state == ThreadState::Ready
    }
}
