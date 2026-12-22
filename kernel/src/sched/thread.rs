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

/// What a blocked thread is waiting for.
#[derive(Debug, Clone, Copy)]
pub struct WaitObject {
    /// Single handle the thread waits on (for NtWaitForSingleObject).
    pub handle: Option<usize>,
    /// Multiple handles the thread waits on (for NtWaitForMultipleObjects).
    pub handles: Option<[usize; 64]>,
    /// Number of valid entries in `handles`.
    pub handle_count: usize,
    /// True when waiting on `handles` requires all to be signaled.
    pub wait_all: bool,
    /// Process index (into `PROCESSES`) when waiting on a process handle.
    /// Process termination wakes these waiters system-wide
    /// (`sched::wake_process`), which a per-process handle table cannot do.
    pub process: Option<usize>,
    /// Absolute PIT tick deadline, if the wait is timed.
    pub deadline: Option<u64>,
    /// NTSTATUS written to the thread's frame when the wait ends.
    pub resume_status: i32,
}

/// One schedulable user thread.
pub struct Thread {
    /// Thread ID. Exported for diagnostics; not read within the kernel crate.
    #[allow(dead_code)]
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
    /// Handle value associated with this thread, used by `WaitForSingleObject`.
    pub handle: Option<usize>,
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
            handle: None,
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
