//! Thread and wait syscalls: NtCreateThread, NtExitThread,
//! NtWaitForSingleObject and NtYieldExecution.

use super::memory;
use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::interrupts::TICKS;
use crate::arch::syscall::SyscallFrame;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{AddressSpace, PAGE_NX, PAGE_USER, PAGE_WRITABLE};
use crate::sched::thread::{Thread, ThreadState, WaitObject};
use crate::win::environment::PEB_ADDR;
use core::sync::atomic::Ordering;
use shakilla_abi::*;

/// User stacks for created threads grow downward from this region.
const THREAD_STACK_BASE: u64 = 0x0000_0000_4000_0000;
const THREAD_STACK_SIZE: u64 = 0x0010_0000; // 1 MiB
/// Per-thread TEB pages live above the main TEB/PEB region.
const TEB_POOL_BASE: u64 = 0x0000_0000_6100_0000;
const MAX_STACK_SIZE: u64 = 16 * 1024 * 1024;
const QPC_UNITS_PER_TICK: u64 = 100_000;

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
pub fn create_thread(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle_ptr = frame.r10;
    let stack_size = frame.rdx;
    let start = frame.r8;
    let parameter = frame.r9;
    let creation_flags = match user::stack_arg(&state.space, frame, 5) {
        Ok(value) => value as u32,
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
    let stack_top = match stack_index
        .saturating_add(1)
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
    if let Err(status) = write_teb(&state.space, teb, 1, tid as u64, stack_base, stack_top) {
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
    thread.handle = Some(handle);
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

    // Commit: the thread becomes visible to the scheduler.
    state.next_tid = tid.saturating_add(1);
    state.next_stack_index = stack_index.saturating_add(1);
    state.next_teb_index = teb_index.saturating_add(1);
    let index = state.threads.len();
    state.threads.push(thread);
    state.handles[handle - 0x200] = Some(ht::Handle::Thread(index));

    Outcome::Status(STATUS_SUCCESS)
}

/// `NtExitThread(ExitStatus)` — ends the calling thread and schedules another.
pub fn exit_thread(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let exit_code = frame.r10 as u32;
    let current = state.current;
    state.threads[current].state = ThreadState::Exited;
    state.threads[current].exit_code = exit_code;
    state.threads[current].wait = None;
    if let Some(handle) = state.threads[current].handle {
        crate::sched::wake_handle(state, handle);
    }
    Outcome::Scheduled
}

fn wait_deadline(state: &ProcessState, timeout_ptr: u64) -> Result<Option<u64>, i32> {
    if timeout_ptr == 0 {
        return Ok(None);
    }
    user::check_range(&state.space, timeout_ptr, 8, false)?;
    let interval = user::read_u64(&state.space, timeout_ptr).map_err(|_| STATUS_ACCESS_VIOLATION)? as i64;
    let now = TICKS.load(Ordering::Relaxed);
    if interval < 0 {
        let ticks = interval
            .unsigned_abs()
            .saturating_add(QPC_UNITS_PER_TICK - 1)
            / QPC_UNITS_PER_TICK;
        Ok(Some(now.saturating_add(ticks.max(1))))
    } else if interval == 0 {
        Ok(None)
    } else {
        let absolute = (interval as u64) / QPC_UNITS_PER_TICK;
        Ok(Some(absolute))
    }
}

/// `NtWaitForSingleObject(HANDLE, BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
///
/// Thread and event handles are waitable. Waiting on an exited thread or a
/// signaled event returns immediately.
pub fn wait_for_single_object(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    let timeout_ptr = frame.r8;
    let deadline = match wait_deadline(state, timeout_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    match ht::get(&state.handles, handle) {
        Some(ht::Handle::Thread(index)) => {
            if state.threads.get(*index).map(|thread| thread.state) == Some(ThreadState::Exited) {
                return Outcome::Status(STATUS_SUCCESS);
            }
        }
        Some(ht::Handle::Event(event)) => {
            if event.signaled {
                return Outcome::Status(STATUS_SUCCESS);
            }
        }
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    }

    let resume_status = if deadline.is_some() {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    };
    crate::sched::block(
        state,
        frame,
        WaitObject {
            handle: Some(handle),
            handles: None,
            handle_count: 0,
            wait_all: false,
            deadline,
            resume_status,
        },
    );
    Outcome::Scheduled
}

/// `NtYieldExecution()` — give another ready thread a chance to run.
pub fn yield_execution(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    if crate::sched::has_other_ready(state) {
        Outcome::Scheduled
    } else {
        Outcome::Status(STATUS_SUCCESS)
    }
}

/// `NtResumeThread(HANDLE ThreadHandle)` — resumes a thread created with
/// `CREATE_SUSPENDED`, moving it from `Suspended` to `Ready`. Returns the
/// previous suspend count (Shakilla tracks only 0 or 1, so this is 0 when the
/// thread was not suspended and 1 when it was).
pub fn resume_thread(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    let Some(ht::Handle::Thread(index)) = ht::get(&state.handles, handle) else {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    };
    let previous = if state.threads[*index].state == ThreadState::Suspended {
        1u32
    } else {
        0u32
    };
    if state.threads[*index].state == ThreadState::Suspended {
        state.threads[*index].state = ThreadState::Ready;
    }
    Outcome::Status(previous as i32)
}

/// Returns `true` when `handle` is already satisfied: an exited thread or a
/// signaled event.
pub(crate) fn is_handle_signaled(state: &ProcessState, handle: usize) -> bool {
    match ht::get(&state.handles, handle) {
        Some(ht::Handle::Thread(index)) => {
            state.threads[*index].state == ThreadState::Exited
        }
        Some(ht::Handle::Event(event)) => event.signaled,
        _ => false,
    }
}

/// `NtWaitForMultipleObjects(HANDLE *Handles, ULONG Count, BOOLEAN WaitAll,
///                            ULONG Milliseconds)` — waits on multiple handles.
/// If `WaitAll` is true, returns when all are signaled; otherwise returns when
/// any one is signaled. The return value is WAIT_OBJECT_0 + index of the first
/// satisfied handle (for WaitAll=FALSE) or WAIT_OBJECT_0 (for WaitAll=TRUE).
pub fn wait_for_multiple_objects(
    state: &mut ProcessState,
    frame: &mut SyscallFrame,
) -> Outcome {
    let handles_ptr = frame.r10 as *const usize;
    let count = frame.rdx as usize;
    let wait_all = frame.r8 != 0;
    let timeout_ptr = frame.r9;

    if count == 0 || count > 64 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(
        &state.space,
        handles_ptr as u64,
        count * 8,
        false,
    ) {
        return Outcome::Status(status);
    }

    let mut handles: [usize; 64] = [0; 64];
    for (i, slot) in handles.iter_mut().take(count).enumerate() {
        *slot = unsafe {
            match user::read_u64(&state.space, handles_ptr.add(i) as u64) {
                Ok(v) => v as usize,
                Err(status) => return Outcome::Status(status),
            }
        };
    }

    // Check for immediate satisfaction.
    if wait_all {
        if handles.iter().take(count).all(|h| is_handle_signaled(state, *h)) {
            return Outcome::Status(WAIT_OBJECT_0 as i32);
        }
    } else {
        for (i, h) in handles.iter().take(count).enumerate() {
            if is_handle_signaled(state, *h) {
                return Outcome::Status((WAIT_OBJECT_0 as i32) + (i as i32));
            }
        }
    }

    let deadline = match wait_deadline(state, timeout_ptr) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    let resume_status = if deadline.is_some() {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    };
    crate::sched::block(
        state,
        frame,
        WaitObject {
            handle: None,
            handles: Some(handles),
            handle_count: count,
            wait_all,
            deadline,
            resume_status,
        },
    );
    Outcome::Scheduled
}
