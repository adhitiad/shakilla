//! Syscall entry/exit (MSR setup, `syscall`/`sysret` glue) and the per-CPU area.
//!
//! Windows x64 syscall ABI:
//!   RAX = syscall number (SSN) on entry, NTSTATUS on return
//!   R10 = arg1, RDX = arg2, R8 = arg3, R9 = arg4
//!   args 5+ at [user_rsp + 0x28 + 8*n]
//!   RCX and R11 are clobbered by SYSCALL/SYSRET (saved user RIP/RFLAGS).
//!
//! GS base protocol:
//!   user mode:   GS.base = TEB,   KERNEL_GS_BASE = &PER_CPU
//!   kernel mode: GS.base = &PER_CPU, KERNEL_GS_BASE = TEB
//! The first instruction of the syscall entry does `swapgs`; the last one before
//! `sysretq` swaps back. Interrupt/exception handlers never execute `swapgs`.

use super::{enable_nx_efer, wrmsr, KERNEL_CS, MSR_FMASK, MSR_GS_BASE, MSR_KERNEL_GS_BASE, MSR_LSTAR, MSR_STAR};
use core::arch::global_asm;
use core::sync::atomic::AtomicU64;

/// Per-CPU data addressed through GS in kernel mode.
/// Layout is hard-coded in the syscall entry assembly:
///   gs:[0] = kernel syscall stack top
///   gs:[8] = scratch slot for the saved user RSP
#[repr(C)]
pub struct PerCpu {
    pub syscall_rsp: AtomicU64,
    pub user_rsp: AtomicU64,
}

#[unsafe(no_mangle)]
static PER_CPU: PerCpu = PerCpu {
    syscall_rsp: AtomicU64::new(0),
    user_rsp: AtomicU64::new(0),
};

#[repr(C, align(16))]
struct SyscallStack([u8; 32 * 1024]);
static mut SYSCALL_STACK: SyscallStack = SyscallStack([0; 32 * 1024]);

/// Register state saved by the syscall entry stub.
/// Keep this layout in sync with `syscall_entry` below.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SyscallFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    /// User return address (SYSCALL saves it in RCX, pushed by the stub).
    pub rip: u64,
    /// User RFLAGS (SYSCALL saves it in R11, pushed by the stub).
    pub rflags: u64,
    /// User stack pointer at the time of the syscall.
    pub user_rsp: u64,
}

global_asm!(
    r#"
.global syscall_entry
syscall_entry:
    swapgs
    mov qword ptr gs:[8], rsp
    mov rsp, qword ptr gs:[0]
    push qword ptr gs:[8]
    push r11
    push rcx
    push rax
    push rbx
    push rcx
    push rdx
    push rsi
    push rdi
    push rbp
    push r8
    push r9
    push r10
    push r11
    push r12
    push r13
    push r14
    push r15
    mov rdi, rsp
    call syscall_dispatch
    pop r15
    pop r14
    pop r13
    pop r12
    pop r11
    pop r10
    pop r9
    pop r8
    pop rbp
    pop rdi
    pop rsi
    pop rdx
    pop rcx
    pop rbx
    pop rax
    pop rcx
    pop r11
    mov rsp, qword ptr [rsp]
    swapgs
    sysretq
"#
);

extern "C" {
    fn syscall_entry();
}

/// Virtual address of the per-CPU area (used as KERNEL_GS_BASE in user mode).
pub fn per_cpu_addr() -> u64 {
    &PER_CPU as *const PerCpu as u64
}

/// Program the syscall MSRs and enable NX + SYSCALL in EFER.
pub fn init() {
    let stack_top = core::ptr::addr_of_mut!(SYSCALL_STACK) as u64 + 32 * 1024;
    PER_CPU.syscall_rsp.store(stack_top, core::sync::atomic::Ordering::Relaxed);
    PER_CPU.user_rsp.store(0, core::sync::atomic::Ordering::Relaxed);

    // STAR[47:32] = kernel CS, STAR[63:48] = SYSRET base. On SYSRET, SS
    // becomes base + 8 (0x18 -> ring-3 0x1B) and CS becomes base + 16
    // (0x20 -> ring-3 0x23), so the base is KERNEL_DS (0x10), not USER_DS.
    let star = ((super::KERNEL_DS as u64) << 48) | ((KERNEL_CS as u64) << 32);
    wrmsr(MSR_STAR, star);
    wrmsr(MSR_LSTAR, syscall_entry as *const () as usize as u64);
    // Clear IF, TF, DF, IOPL, NT, AC on syscall entry.
    wrmsr(MSR_FMASK, 0x47700);
    enable_nx_efer();

    let percpu = per_cpu_addr();
    wrmsr(MSR_GS_BASE, percpu);
    wrmsr(MSR_KERNEL_GS_BASE, percpu);
}

/// Install the user TEB as GS base and the per-CPU area as KERNEL_GS_BASE.
/// After this call the kernel must not use GS-relative addressing until it
/// enters the kernel through `syscall` (which swaps the bases back).
pub fn set_user_gs(teb: u64) {
    wrmsr(MSR_GS_BASE, teb);
    wrmsr(MSR_KERNEL_GS_BASE, per_cpu_addr());
}

/// Restore the kernel GS base (used when returning to kernel code).
/// Exported for arch-level use; `set_user_gs`/`set_next_user_gs` are the
/// primary entry points, so this is not called in normal operation.
#[allow(dead_code)]
pub fn set_kernel_gs() {
    wrmsr(MSR_GS_BASE, per_cpu_addr());
    wrmsr(MSR_KERNEL_GS_BASE, per_cpu_addr());
}

/// Prepare the GS bases for the next thread before the syscall epilogue.
///
/// The syscall entry stub ends with `swapgs; sysretq`. In kernel mode
/// `GS_BASE` must stay on the per-CPU area while `KERNEL_GS_BASE` holds the
/// target thread's TEB, so the epilogue `swapgs` puts that TEB into `GS_BASE`
/// for user mode.
pub fn set_next_user_gs(teb: u64) {
    wrmsr(MSR_GS_BASE, per_cpu_addr());
    wrmsr(MSR_KERNEL_GS_BASE, teb);
}

#[unsafe(no_mangle)]
pub extern "C" fn syscall_dispatch(frame: *mut SyscallFrame) {
    // SAFETY: The syscall entry stub passes a pointer to the frame it built on
    // the kernel syscall stack; it stays valid for the duration of this call.
    let frame = unsafe { &mut *frame };
    crate::syscalls::dispatch(frame);
}
