//! Vectored exception handling: NtAddVectoredExceptionHandler,
//! NtRemoveVectoredExceptionHandler, NtExceptionComplete.
//!
//! When an exception occurs in user mode, the kernel walks the per-process
//! vectored exception handler (VEH) list and invokes each handler in user
//! mode through a trampoline page. A handler may return
//! EXCEPTION_CONTINUE_EXECUTION (resume at the faulting instruction),
//! EXCEPTION_CONTINUE_SEARCH (try the next handler), or any other value
//! (unhandled → process terminates).

use crate::arch::interrupts::InterruptFrame;
use crate::arch::syscall::SyscallFrame;
use crate::sched::thread::SavedUserContext;
use shakilla_abi::*;

use super::{user, Outcome, ProcessState, VeHandler};

// ---------------------------------------------------------------------------
// Exception record structures (Windows x64 layout, #[repr(C)])
// ---------------------------------------------------------------------------

/// `EXCEPTION_RECORD` (148 bytes).
#[repr(C)]
pub struct ExceptionRecord {
    pub exception_code: i32,
    pub exception_flags: u32,
    pub exception_record: *mut ExceptionRecord,
    pub exception_address: usize,
    pub number_parameters: u32,
    pub _pad: u32,
    pub exception_information: [usize; 15],
}

/// `CONTEXT` (x64, minimal control subset).
#[repr(C)]
pub struct Context {
    pub p1_home: u64,
    pub p2_home: u64,
    pub p3_home: u64,
    pub p4_home: u64,
    pub p5_home: u64,
    pub p6_home: u64,
    pub context_flags: u32,
    pub _pad0: u32,
    pub seg_cs: u16,
    pub seg_ds: u16,
    pub seg_es: u16,
    pub seg_fs: u16,
    pub seg_gs: u16,
    pub seg_ss: u16,
    pub eflags: u64,
    pub dr0: u64,
    pub dr1: u64,
    pub dr2: u64,
    pub dr3: u64,
    pub dr6: u64,
    pub dr7: u64,
    pub rax: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rbx: u64,
    pub rsp: u64,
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
    pub rip: u64,
}

/// `EXCEPTION_POINTERS` (16 bytes).
#[repr(C)]
pub struct ExceptionPointers {
    pub exception_record: *mut ExceptionRecord,
    pub context_record: *mut Context,
}

// ---------------------------------------------------------------------------
// Trampoline page: one user-mapped page containing `syscall; ret`.
// Address is fixed so the kernel and the trampoline agree.
// ---------------------------------------------------------------------------

/// User-mode address of the exception-return trampoline page.
pub const EXCEPTION_TRAMPOLINE_ADDR: usize = 0xFFF0_0000;

// ---------------------------------------------------------------------------
// VEH registration syscalls
// ---------------------------------------------------------------------------

/// `NtAddVectoredExceptionHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
///
/// Registers a vectored exception handler. Returns `STATUS_SUCCESS`;
/// `NtRemoveVectoredExceptionHandler` identifies the handler by its address
/// argument, so no handle value is needed (and returning the address as an
/// NTSTATUS would truncate 64-bit user addresses).
pub fn add_vectored_exception_handler(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let first = frame.rdx != 0;
    let handler = frame.r8 as usize;
    if handler == 0 || handler >= user::USER_LIMIT as usize {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // The dispatcher loads this address into RIP when an exception occurs;
    // only addresses inside a loaded module image can be trusted to hold
    // executable code (TASK-05).
    let handler_va = handler as u64;
    let in_module = state.modules.iter().any(|module| {
        match module.pe.size_of_image() {
            Ok(size) => {
                handler_va >= module.base
                    && handler_va < module.base.saturating_add(size as u64)
            }
            Err(_) => false,
        }
    });
    if !in_module {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if state.veh_handlers.iter().any(|h| h.handler == handler) {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    state.veh_handlers.push(VeHandler { handler, first });
    // First handlers before last handlers; stable within each group.
    state
        .veh_handlers
        .sort_by(|a, b| b.first.cmp(&a.first));
    Outcome::Status(STATUS_SUCCESS)
}

/// `NtRemoveVectoredExceptionHandler(PVECTORED_EXCEPTION_HANDLER Handler)`
pub fn remove_vectored_exception_handler(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let handler = frame.r8 as usize;
    match state
        .veh_handlers
        .iter()
        .position(|h| h.handler == handler)
    {
        Some(index) => {
            state.veh_handlers.remove(index);
            // Adjust the current index if we removed a handler before it.
            let thread = &mut state.threads[state.current];
            if thread.current_veh_index > index {
                thread.current_veh_index -= 1;
            }
            if thread.current_veh_index >= state.veh_handlers.len() {
                thread.current_veh_index = 0;
            }
            Outcome::Status(STATUS_SUCCESS)
        }
        None => Outcome::Status(STATUS_INVALID_HANDLE),
    }
}

/// `NtExceptionComplete(NTSTATUS Disposition)`
///
/// Called by the exception-return trampoline after a VEH handler returns.
/// Disposition values:
///   EXCEPTION_CONTINUE_EXECUTION (0) → resume original execution
///   EXCEPTION_CONTINUE_SEARCH (1)    → try next VEH handler
///   other                            → unhandled, terminate process
pub fn exception_complete(processes: &mut alloc::vec::Vec<crate::syscalls::Process>, current_idx: usize, frame: &mut SyscallFrame) -> Outcome {
    let disposition = frame.r10 as u32;
    let state = &mut processes[current_idx].state;
    let thread = &mut state.threads[state.current];
    match thread.exception_context.take() {
        Some(saved) => match disposition {
            0 => {
                // EXCEPTION_CONTINUE_EXECUTION → resume original execution.
                frame.rip = saved.rip;
                frame.user_rsp = saved.rsp;
                frame.rflags = saved.rflags;
                frame.rax = saved.rax;
                frame.rcx = saved.rcx;
                frame.rdx = saved.rdx;
                frame.rbx = saved.rbx;
                frame.rbp = saved.rbp;
                frame.rsi = saved.rsi;
                frame.rdi = saved.rdi;
                frame.r8 = saved.r8;
                frame.r9 = saved.r9;
                frame.r10 = saved.r10;
                frame.r11 = saved.r11;
                frame.r12 = saved.r12;
                frame.r13 = saved.r13;
                frame.r14 = saved.r14;
                frame.r15 = saved.r15;
                thread.current_veh_index = 0;
                thread.veh_stack_ptr = 0;
                thread.veh_pointers_va = 0;
                // `frame.rax` now holds the restored user RAX (saved.rax);
                // dispatch must not overwrite it with a status value, so the
                // handler returns Outcome::Frame (TASK-05 T5-02).
                Outcome::Frame
            }
            1 => {
                // EXCEPTION_CONTINUE_SEARCH → try next VEH handler.
                thread.current_veh_index += 1;
                if thread.current_veh_index < state.veh_handlers.len() {
                    let handler = state.veh_handlers[thread.current_veh_index].handler;
                    // Re-use the exception info already on the user stack.
                    frame.rip = handler as u64;
                    frame.user_rsp = thread.veh_stack_ptr;
                    frame.rcx = thread.veh_pointers_va;
                    frame.rflags = 0x202;
                    thread.exception_context = Some(saved);
                    // The live frame carries the next handler's entry state;
                    // dispatch must not touch `frame.rax`.
                    Outcome::Frame
                } else {
                    // No more handlers: terminate only this process.
                    crate::syscalls::process::terminate_current_process(processes, current_idx, 1)
                }
            }
            _ => {
                // Unhandled: terminate only this process.
                crate::syscalls::process::terminate_current_process(processes, current_idx, 1)
            }
        },
        None => Outcome::Status(STATUS_INVALID_HANDLE),
    }
}

// ---------------------------------------------------------------------------
// Exception dispatch from user mode
// ---------------------------------------------------------------------------

/// Save the user register context from an exception frame into a
/// `SavedUserContext`.
fn save_user_context(
    rip: u64,
    _cs: u64,
    rflags: u64,
    rsp: u64,
    _ss: u64,
    rax: u64,
    rcx: u64,
    rdx: u64,
    rbx: u64,
    rbp: u64,
    rsi: u64,
    rdi: u64,
    r8: u64,
    r9: u64,
    r10: u64,
    r11: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
) -> SavedUserContext {
    SavedUserContext {
        rip,
        rsp,
        rflags,
        rax,
        rcx,
        rdx,
        rbx,
        rbp,
        rsi,
        rdi,
        r8,
        r9,
        r10,
        r11,
        r12,
        r13,
        r14,
        r15,
    }
}

/// Dispatch a user-mode exception to registered VEH handlers.
///
/// Modifies `frame` to transfer control to the first VEH handler when a
/// handler is available. Returns `true` if the frame was modified (the
/// caller should return through SYSRET/iretq to enter the handler).
/// Returns `false` if no handler is registered.
///
/// # Safety
/// User memory writes are validated through `user::*` helpers before
/// producing side effects. The caller holds the process state lock.
/// Dispatch a user-mode exception to registered VEH handlers.
///
/// Modifies `frame` to transfer control to the first VEH handler when a
/// handler is available. Returns `true` if the frame was modified (the
/// caller should return through SYSRET/iretq to enter the handler).
/// Returns `false` if no handler is registered.
///
/// # Safety
/// User memory writes are validated through `user::*` helpers before
/// producing side effects.
pub fn dispatch_user_exception(frame: &mut InterruptFrame) -> bool {
    match crate::syscalls::with_current_process(|process| {
        dispatch_user_exception_inner(&mut process.state, frame)
    }) {
        Some(result) => result,
        None => false,
    }
}

fn dispatch_user_exception_inner(
    state: &mut ProcessState,
    frame: &mut InterruptFrame,
) -> bool {
    if state.veh_handlers.is_empty() {
        return false;
    }
    // A fault while an exception is already being dispatched (for example a
    // VEH handler touching a bad address) must not recurse and livelock the
    // kernel; treat it as fatal instead (TASK-05).
    let thread = &mut state.threads[state.current];
    if thread.exception_context.is_some() {
        return false;
    }

    // Save the original user context so we can resume or re-dispatch.
    thread.exception_context = Some(save_user_context(
        frame.rip, frame.cs, frame.rflags, frame.rsp, frame.ss,
        frame.rax, frame.rcx, frame.rdx, frame.rbx, frame.rbp,
        frame.rsi, frame.rdi, frame.r8, frame.r9, frame.r10, frame.r11,
        frame.r12, frame.r13, frame.r14, frame.r15,
    ));

    // Build exception info on the user stack below the current RSP.
    const STACK_SIZE: u64 = 0x1000;
    let stack_top = frame.rsp & !(STACK_SIZE - 1);
    let new_rsp = stack_top - STACK_SIZE;

    // Validate the user stack range.
    if let Err(status) = user::check_range(&state.space, new_rsp, STACK_SIZE as usize, true) {
        crate::kprintln!("[veh] user stack not writable: {:#x}", status);
        let thread = &mut state.threads[state.current];
        thread.exception_context = None;
        return false;
    }

    // Layout on the user stack (growing downward):
    //   new_rsp + 0x000 : return address (trampoline)
    //   new_rsp + 0x008 : EXCEPTION_RECORD
    //   new_rsp + 0x100 : CONTEXT
    //   new_rsp + 0x300 : EXCEPTION_POINTERS
    const RET_ADDR_OFF: u64 = 0x000;
    const REC_OFF: u64 = 0x008;
    const CTX_OFF: u64 = 0x100;
    const PTR_OFF: u64 = 0x300;

    let rec_va = new_rsp + REC_OFF;
    let ctx_va = new_rsp + CTX_OFF;
    let ptr_va = new_rsp + PTR_OFF;

    // Build EXCEPTION_RECORD.
    let mut record = ExceptionRecord {
        exception_code: match frame.vector {
            14 => STATUS_ACCESS_VIOLATION,
            6 => STATUS_ILLEGAL_INSTRUCTION,
            12 => STATUS_STACK_OVERFLOW,
            _ => STATUS_UNSUCCESSFUL,
        },
        exception_flags: 0,
        exception_record: core::ptr::null_mut(),
        exception_address: frame.rip as usize,
        number_parameters: 0,
        _pad: 0,
        exception_information: [0; 15],
    };
    if frame.vector == 14 {
        // Page fault: error code in ExceptionInformation[0].
        record.number_parameters = 1;
        record.exception_information[0] = frame.error_code as usize;
    }

    // Build CONTEXT.
    let context = Context {
        p1_home: 0,
        p2_home: 0,
        p3_home: 0,
        p4_home: 0,
        p5_home: 0,
        p6_home: 0,
        context_flags: 0x10007, // CONTEXT_CONTROL
        _pad0: 0,
        seg_cs: frame.cs as u16,
        seg_ds: 0x10,
        seg_es: 0x10,
        seg_fs: 0,
        seg_gs: 0,
        seg_ss: frame.ss as u16,
        eflags: frame.rflags,
        dr0: 0, dr1: 0, dr2: 0, dr3: 0, dr6: 0, dr7: 0,
        rax: frame.rax,
        rcx: frame.rcx,
        rdx: frame.rdx,
        rbx: frame.rbx,
        rsp: frame.rsp,
        rbp: frame.rbp,
        rsi: frame.rsi,
        rdi: frame.rdi,
        r8: frame.r8,
        r9: frame.r9,
        r10: frame.r10,
        r11: frame.r11,
        r12: frame.r12,
        r13: frame.r13,
        r14: frame.r14,
        r15: frame.r15,
        rip: frame.rip,
    };

    // Build EXCEPTION_POINTERS.
    let pointers = ExceptionPointers {
        exception_record: rec_va as *mut ExceptionRecord,
        context_record: ctx_va as *mut Context,
    };

    // Write all three structures to user memory.
    let write_result = (|| -> Result<(), i32> {
        let rec_bytes = unsafe {
            core::slice::from_raw_parts(
                &record as *const ExceptionRecord as *const u8,
                core::mem::size_of::<ExceptionRecord>(),
            )
        };
        user::write_bytes(&state.space, rec_va, rec_bytes)?;

        let ctx_bytes = unsafe {
            core::slice::from_raw_parts(
                &context as *const Context as *const u8,
                core::mem::size_of::<Context>(),
            )
        };
        user::write_bytes(&state.space, ctx_va, ctx_bytes)?;

        let ptr_bytes = unsafe {
            core::slice::from_raw_parts(
                &pointers as *const ExceptionPointers as *const u8,
                core::mem::size_of::<ExceptionPointers>(),
            )
        };
        user::write_bytes(&state.space, ptr_va, ptr_bytes)?;

        // Write the return address (trampoline) at the top of the stack.
        let ret_addr: [u8; 8] = (EXCEPTION_TRAMPOLINE_ADDR as u64).to_le_bytes();
        user::write_bytes(&state.space, new_rsp + RET_ADDR_OFF, &ret_addr)?;

        Ok(())
    })();

    if let Err(status) = write_result {
        crate::kprintln!("[veh] failed to write exception info: {:#x}", status);
        let thread = &mut state.threads[state.current];
        thread.exception_context = None;
        return false;
    }

    // Set up tracking for VEH dispatch chain.
    let thread = &mut state.threads[state.current];
    thread.current_veh_index = 0;
    thread.veh_stack_ptr = new_rsp + RET_ADDR_OFF;
    thread.veh_pointers_va = ptr_va;

    // Set up the frame to call the first VEH handler.
    let handler = state.veh_handlers[0].handler;
    thread.exception_context = Some(save_user_context(
        frame.rip, frame.cs, frame.rflags, frame.rsp, frame.ss,
        frame.rax, frame.rcx, frame.rdx, frame.rbx, frame.rbp,
        frame.rsi, frame.rdi, frame.r8, frame.r9, frame.r10, frame.r11,
        frame.r12, frame.r13, frame.r14, frame.r15,
    ));

    // Modify registers for the handler call:
    //   RCX = pointer to EXCEPTION_POINTERS (arg 1)
    //   RSP = new stack with return address
    //   RIP = handler address
    //   RFLAGS = 0x202 (IF=1)
    frame.rip = handler as u64;
    frame.rsp = new_rsp + RET_ADDR_OFF;
    frame.rcx = ptr_va;
    frame.rflags = 0x202;

    true
}
