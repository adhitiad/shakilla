//! Thread lifecycle syscalls: NtCreateThread, NtExitThread, NtResumeThread
//! and NtYieldExecution. The wait syscalls (NtWaitForSingleObject /
//! NtWaitForMultipleObjects) live in `waits.rs`.

use super::memory;
use super::{handles as ht, user, Outcome, Process, ProcessState};
use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{AddressSpace, PAGE_NX, PAGE_USER, PAGE_WRITABLE};
use crate::sched::thread::{Thread, ThreadState};
use crate::win::environment::PEB_ADDR;
use shakilla_abi::*;

/// User stacks for created threads grow downward from this region.
const THREAD_STACK_BASE: u64 = 0x0000_0000_4000_0000;
const THREAD_STACK_SIZE: u64 = 0x0010_0000; // 1 MiB
/// Per-thread TEB pages live above the main TEB/PEB region.
const TEB_POOL_BASE: u64 = 0x0000_0000_6100_0000;
const MAX_STACK_SIZE: u64 = 16 * 1024 * 1024;

const USER_RW_NOEXEC: u64 = PAGE_USER | PAGE_WRITABLE | PAGE_NX;

// TEB field offsets (Windows x64).
const TEB_STACK_BASE: u64 = 0x08;
const TEB_STACK_LIMIT: u64 = 0x10;
const TEB_SELF: u64 = 0x30;
const TEB_UNIQUE_PROCESS: u64 = 0x40;
const TEB_UNIQUE_THREAD: u64 = 0x48;
const TEB_PEB: u64 = 0x60;

fn map_pages(space: &AddressSpace, base: u64, size: u64) -> Result<(), i32> {
    let mut offset = 0u64;
    while offset < size {
        if space
            .map_new_page(base + offset, USER_RW_NOEXEC)
            .is_none()
        {
            // Release pages mapped before the failure so a failed syscall
            // leaves no partial stack/TEB region behind.
            memory::unmap_and_free(space, base, offset);
            return Err(STATUS_NO_MEMORY);
        }
        offset += PAGE_SIZE;
    }
    Ok(())
}

fn write_teb(
    space: &AddressSpace,
    teb: u64,
    pid: u64,
    tid: u64,
    stack_base: u64,
    stack_top: u64,
) -> Result<(), i32> {
    space
        .write_u64(teb + TEB_STACK_BASE, stack_top)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    space
        .write_u64(teb + TEB_STACK_LIMIT, stack_base)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    space
        .write_u64(teb + TEB_SELF, teb)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    space
        .write_u64(teb + TEB_UNIQUE_PROCESS, pid)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    space
        .write_u64(teb + TEB_UNIQUE_THREAD, tid)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    space
        .write_u64(teb + TEB_PEB, PEB_ADDR)
        .map_err(|_| STATUS_ACCESS_VIOLATION)?;
    Ok(())
}

/// `NtCreateThread(PHANDLE, ULONG StackSize, ULONG_PTR StartAddress,
///                 ULONG_PTR Parameter, ULONG CreationFlags, PULONG ThreadId)`
///
/// Shakilla's own simplified thread-creation syscall. `kernel32!CreateThread`
/// wraps it with the real Win32 signature.
pub fn create_thread(state: &mut ProcessState, frame: &SyscallFrame, pid: u32) -> Outcome {
    let handle_ptr = frame.r10;
    let stack_size = frame.rdx;
    let start = frame.r8;
    let parameter = frame.r9;
    let creation_flags = match user::stack_arg_u32(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let tid_ptr = match user::stack_arg(&state.space, frame, 6) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    if start == 0 || start >= user::USER_LIMIT {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if creation_flags & !CREATE_SUSPENDED != 0 {
        return Outcome::Status(STATUS_NOT_SUPPORTED);
    }
    if let Err(status) = user::check_range(&state.space, handle_ptr, 8, true) {
        return Outcome::Status(status);
    }
    // Win32 `CreateThread` allows a NULL thread-id pointer and the kernel32
    // wrapper forwards NULL unchanged; page 0 is never mapped, so only
    // validate and write the id when the caller asked for it.
    if tid_ptr != 0 {
        if let Err(status) = user::check_range(&state.space, tid_ptr, 4, true) {
            return Outcome::Status(status);
        }
    }

    let size = if stack_size == 0 {
        THREAD_STACK_SIZE
    } else {
        // Checked round-up: a user-controlled `stack_size` near `u64::MAX`
        // would otherwise wrap around to a small size (TASK-05).
        match stack_size.checked_add(PAGE_SIZE - 1) {
            Some(rounded) => rounded & !(PAGE_SIZE - 1),
            None => return Outcome::Status(STATUS_INVALID_PARAMETER),
        }
    };
    if size > MAX_STACK_SIZE {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // Reject TID space exhaustion before making any mapping changes; using
    // the last TID would leave `next_tid` unable to advance without aliasing.
    let next_tid = match state.next_tid.checked_add(1) {
        Some(value) => value,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };

    let exit_trampoline = match crate::loader::find_export(
        &state.space,
        &state.modules,
        "ntdll.dll",
        "RtlUserThreadStart",
    ) {
        Ok(address) => address,
        Err(_) => return Outcome::Status(STATUS_NOT_IMPLEMENTED),
    };
    let entry_thunk = match crate::loader::find_export(
        &state.space,
        &state.modules,
        "ntdll.dll",
        "RtlUserThreadStartThunk",
    ) {
        Ok(address) => address,
        Err(_) => return Outcome::Status(STATUS_NOT_IMPLEMENTED),
    };

    let stack_index = state.next_stack_index;
    let teb_index = state.next_teb_index;
    // Each created thread consumes whole 1 MiB stack slots from
    // THREAD_STACK_BASE, so a stack larger than 1 MiB (up to 16 MiB) gets
    // enough contiguous slots instead of colliding with the previous one.
    let stack_slots = match size.checked_add(THREAD_STACK_SIZE - 1) {
        Some(rounded) => rounded / THREAD_STACK_SIZE,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    let stack_end_index = match stack_index.checked_add(stack_slots) {
        Some(value) => value,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    let stack_top = match stack_end_index
        .checked_mul(THREAD_STACK_SIZE)
        .and_then(|end| THREAD_STACK_BASE.checked_add(end))
    {
        Some(value) => value,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    let teb = match teb_index
        .checked_mul(PAGE_SIZE)
        .and_then(|offset| TEB_POOL_BASE.checked_add(offset))
    {
        Some(value) => value,
        None => return Outcome::Status(STATUS_NO_MEMORY),
    };
    let stack_base = stack_top - size;
    if stack_base < THREAD_STACK_BASE || teb >= TEB_POOL_BASE + 0x1000_0000 {
        return Outcome::Status(STATUS_NO_MEMORY);
    }
    // The fixed 1 MiB stack slots and the TEB pool can overlap other
    // mappings: a stack larger than one slot, or enough threads to reach the
    // main stack/TEB region. `map_page` overwrites an existing leaf entry
    // silently, so reject ranges that are not free instead (TASK-05).
    if !state.space.is_range_free(stack_base, size)
        || !state.space.is_range_free(teb, PAGE_SIZE)
    {
        return Outcome::Status(STATUS_CONFLICTING_ADDRESSES);
    }

    // Map the new thread's stack and TEB. Every failure path below rolls
    // back the mappings it already created, so a failed `NtCreateThread`
    // leaves neither orphan pages nor a schedulable thread whose handle the
    // caller never received (TASK-05 failure-path consistency).
    if let Err(status) = map_pages(&state.space, stack_base, size) {
        return Outcome::Status(status);
    }
    if let Err(status) = map_pages(&state.space, teb, PAGE_SIZE) {
        memory::unmap_and_free(&state.space, stack_base, size);
        return Outcome::Status(status);
    }
    let initial_rsp = stack_top - 8;
    if let Err(status) = user::write_u64(&state.space, initial_rsp, exit_trampoline) {
        memory::unmap_and_free(&state.space, teb, PAGE_SIZE);
        memory::unmap_and_free(&state.space, stack_base, size);
        return Outcome::Status(status);
    }
    let tid = state.next_tid;
    if let Err(status) = write_teb(&state.space, teb, pid as u64, tid as u64, stack_base, stack_top) {
        memory::unmap_and_free(&state.space, teb, PAGE_SIZE);
        memory::unmap_and_free(&state.space, stack_base, size);
        return Outcome::Status(status);
    }

    let handle = match ht::allocate(&mut state.handles) {
        Some(handle) => handle,
        None => {
            memory::unmap_and_free(&state.space, teb, PAGE_SIZE);
            memory::unmap_and_free(&state.space, stack_base, size);
            return Outcome::Status(STATUS_NO_MEMORY);
        }
    };
    // Install the handle before publishing output values; if any user write
    // fails below, the slot object and generation bump are rolled back.
    if !ht::set(
        &mut state.handles,
        handle,
        ht::Handle::Thread { pid, tid },
    ) {
        memory::unmap_and_free(&state.space, teb, PAGE_SIZE);
        memory::unmap_and_free(&state.space, stack_base, size);
        return Outcome::Status(STATUS_NO_MEMORY);
    }

    // SAFETY: `SyscallFrame` is a plain register snapshot; zero is a valid
    // starting context for every general-purpose register.
    let mut thread_frame: SyscallFrame = unsafe { core::mem::zeroed() };
    // `SYSRET` puts the user RIP into RCX, so the parameter travels in R10 and
    // the start address in R8; `RtlUserThreadStartThunk` moves it into RCX.
    thread_frame.rip = entry_thunk;
    thread_frame.user_rsp = initial_rsp;
    thread_frame.rflags = 0x202;
    thread_frame.r8 = start;
    thread_frame.r10 = parameter;
    thread_frame.rax = 0;

    let mut thread = Thread::new(
        tid,
        thread_frame,
        teb,
        stack_base,
        stack_top,
        if creation_flags & CREATE_SUSPENDED != 0 {
            ThreadState::Suspended
        } else {
            ThreadState::Ready
        },
    );
    // Size the new thread's TLS vector to the slots allocated so far so
    // `NtTls` set/get/free behave on it like on the main thread instead of
    // failing with STATUS_INVALID_PARAMETER for every allocated slot.
    thread.tls = alloc::vec![None; state.tls_slots];

    // Deliver the output parameters before the thread becomes schedulable.
    // If either write fails, the handle and the mappings are rolled back and
    // no thread runs. The handle write is the commit point for user
    // visibility.
    if tid_ptr != 0 {
        if let Err(status) = user::write_u32(&state.space, tid_ptr, tid) {
            ht::remove(&mut state.handles, handle);
            memory::unmap_and_free(&state.space, teb, PAGE_SIZE);
            memory::unmap_and_free(&state.space, stack_base, size);
            return Outcome::Status(status);
        }
    }
    if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
        ht::remove(&mut state.handles, handle);
        memory::unmap_and_free(&state.space, teb, PAGE_SIZE);
        memory::unmap_and_free(&state.space, stack_base, size);
        return Outcome::Status(status);
    }

    // Commit: the thread becomes visible to the scheduler. The handle is
    // already installed, and every fallible step above has completed.
    state.next_tid = next_tid;
    state.next_stack_index = stack_end_index;
    state.next_teb_index = teb_index.saturating_add(1);
    state.threads.push(thread);

    Outcome::Status(STATUS_SUCCESS)
}

/// `NtExitThread(ExitStatus)` — ends the calling thread and schedules another.
///
/// When the exiting thread was the last live thread of its process, the
/// process terminates with this thread's exit code (Windows semantics, K3):
/// cross-process waiters on the process handle are woken and the run either
/// continues in another process or ends with this status.
pub fn exit_thread(
    processes: &mut [Process],
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let exit_code = frame.r10 as u32;
    let current = processes[current_idx].state.current;
    {
        let state = &mut processes[current_idx].state;
        state.threads[current].state = ThreadState::Exited;
        state.threads[current].exit_code = exit_code;
        state.threads[current].wait = None;
    }
    let last_live = !processes[current_idx]
        .state
        .threads
        .iter()
        .any(|t| t.state != ThreadState::Exited);
    if last_live {
        return crate::syscalls::process::terminate_current_process(
            processes, current_idx, exit_code,
        );
    }
    // Wake thread waiters (same process or a parent holding a cross-process
    // thread handle for this TID).
    crate::sched::wake::wake_waiters(processes);
    Outcome::Scheduled
}

/// `NtYieldExecution()` — give another ready thread a chance to run.
pub fn yield_execution(state: &mut ProcessState, _frame: &mut SyscallFrame) -> Outcome {
    if crate::sched::has_other_ready(state) {
        Outcome::Scheduled
    } else {
        Outcome::Status(STATUS_SUCCESS)
    }
}

/// `NtSetThreadPriority(HANDLE ThreadHandle, int BasePriority)`
///
/// Shakilla's simplified native form of Windows
/// `NtSetInformationThread(ThreadPriority)`. The handle is either
/// `CURRENT_THREAD` or a generation-tagged thread handle in the caller's
/// table; the base priority is clamped to the Windows 0..=31 range.
pub fn set_thread_priority(
    processes: &mut [Process],
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    // The upper half of a 32-bit integer argument is not part of the ABI.
    let requested = (frame.rdx as u32 as i32).clamp(0, 31);
    let (pid, tid) = if handle == CURRENT_THREAD {
        let process = &processes[current_idx];
        (
            process.pid,
            process.state.threads[process.state.current].id,
        )
    } else {
        match ht::get(&processes[current_idx].state.handles, handle) {
            Some(ht::Handle::Thread { pid, tid }) => (*pid, *tid),
            _ => return Outcome::Status(STATUS_INVALID_HANDLE),
        }
    };
    let Some(process_index) = super::find_process_index(processes, pid) else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };
    let Some(thread) = processes[process_index]
        .state
        .threads
        .iter_mut()
        .find(|thread| thread.id == tid)
    else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };
    if thread.state == ThreadState::Exited {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    thread.priority = requested;
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtResumeThread(HANDLE ThreadHandle)` — resumes a thread created with
/// `CREATE_SUSPENDED`, moving it from `Suspended` to `Ready`. Returns the
/// previous suspend count (Shakilla tracks only 0 or 1, so this is 0 when the
/// thread was not suspended and 1 when it was).
///
/// Thread handles carry `(pid, tid)`, so a parent can resume a suspended
/// child's main thread through the handle it received from `NtCreateProcess`
/// (TASK-06).
pub fn resume_thread(
    processes: &mut [Process],
    current_idx: usize,
    frame: &SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let (pid, tid) = match ht::get(&processes[current_idx].state.handles, handle) {
        Some(ht::Handle::Thread { pid, tid }) => (*pid, *tid),
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    };
    let Some(target_idx) = super::find_process_index(processes, pid) else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };
    let process = &mut processes[target_idx];
    if process.has_exited() {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    let Some(thread) = process.state.threads.iter_mut().find(|t| t.id == tid) else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };
    if thread.state == ThreadState::Exited {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }
    let previous = if thread.state == ThreadState::Suspended {
        thread.state = ThreadState::Ready;
        1u32
    } else {
        0u32
    };
    Outcome::Status(previous as i32)
}


