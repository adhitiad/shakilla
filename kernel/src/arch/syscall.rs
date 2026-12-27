//! Syscall entry/exit (MSR setup, `syscall`/`sysret` glue) and the per-CPU area.
//!
//! Windows x64 syscall ABI:
//!   RAX = syscall number (SSN) on entry, NTSTATUS on return
//!   R10 = arg1, RDX = arg2, R8 = arg3, R9 = arg4
//!   args 5+ at [user_rsp + 0x28 + 8*n]
//!   RCX and R11 are clobbered by SYSCALL/SYSRET (saved user RIP/RFLAGS).
//!
//! GS base protocol:
//!   user mode:   GS.base = TEB,   KERNEL_GS_BASE = &PER_CPUS[cpu]
//!   kernel mode: GS.base = &PER_CPUS[cpu], KERNEL_GS_BASE = TEB
//! The first instruction of the syscall entry does `swapgs`; the last one before
//! `sysretq` swaps back. Interrupt/exception handlers never execute `swapgs`.

use super::{
    enable_nx_efer, rdmsr, wrmsr, KERNEL_CS, MAX_CPUS, MSR_FMASK, MSR_GS_BASE,
    MSR_KERNEL_GS_BASE, MSR_LSTAR, MSR_STAR,
};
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
    /// Logical CPU index at `gs:16`, read by ring-0 interrupt handlers.
    pub cpu_index: AtomicU64,
}

impl PerCpu {
    const fn new() -> Self {
        Self {
            syscall_rsp: AtomicU64::new(0),
            user_rsp: AtomicU64::new(0),
            cpu_index: AtomicU64::new(0),
        }
    }
}

const _: () = {
    assert!(core::mem::offset_of!(PerCpu, syscall_rsp) == 0);
    assert!(core::mem::offset_of!(PerCpu, user_rsp) == 8);
    assert!(core::mem::offset_of!(PerCpu, cpu_index) == 16);
};

/// One entry per logical CPU; index 0 is the bootstrap processor.
#[unsafe(no_mangle)]
static PER_CPUS: [PerCpu; MAX_CPUS] = [const { PerCpu::new() }; MAX_CPUS];

/// Kernel stack used by the syscall entry stub. `UnsafeCell` keeps the array
/// writable: a plain immutable static may be placed in `.rodata`, and the stub
/// pushes onto this memory.
#[repr(C, align(16))]
struct SyscallStack(core::cell::UnsafeCell<[u8; 32 * 1024]>);
// SAFETY: each CPU uses only its own slot, and only through the syscall entry
// stub's stack pointer (no Rust references into it).
unsafe impl Sync for SyscallStack {}
static SYSCALL_STACKS: [SyscallStack; MAX_CPUS] =
    [const { SyscallStack(core::cell::UnsafeCell::new([0; 32 * 1024])) }; MAX_CPUS];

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

/// Virtual address of a logical CPU's per-CPU area (used as KERNEL_GS_BASE in
/// user mode).
pub fn per_cpu_addr(cpu: usize) -> u64 {
    &PER_CPUS[cpu] as *const PerCpu as u64
}

/// Program the syscall MSRs of the calling CPU and enable NX + SYSCALL in EFER.
///
/// Every CPU must run this for itself (MSRs and the GS base are per-CPU); the
/// bootstrap processor calls it during boot, application processors call it
/// from their startup path with their own logical index.
pub fn init(cpu: usize) {
    let stack_top = SYSCALL_STACKS[cpu].0.get() as u64 + 32 * 1024;
    PER_CPUS[cpu]
        .syscall_rsp
        .store(stack_top, core::sync::atomic::Ordering::Relaxed);
    PER_CPUS[cpu]
        .user_rsp
        .store(0, core::sync::atomic::Ordering::Relaxed);
    PER_CPUS[cpu]
        .cpu_index
        .store(cpu as u64, core::sync::atomic::Ordering::Relaxed);

    // STAR[47:32] = kernel CS, STAR[63:48] = SYSRET base. On SYSRET, SS
    // becomes base + 8 (0x18 -> ring-3 0x1B) and CS becomes base + 16
    // (0x20 -> ring-3 0x23), so the base is KERNEL_DS (0x10), not USER_DS.
    let star = ((super::KERNEL_DS as u64) << 48) | ((KERNEL_CS as u64) << 32);
    wrmsr(MSR_STAR, star);
    wrmsr(MSR_LSTAR, syscall_entry as *const () as usize as u64);
    // Clear IF, TF, DF, IOPL, NT, AC on syscall entry.
    wrmsr(MSR_FMASK, 0x47700);
    enable_nx_efer();

    let percpu = per_cpu_addr(cpu);
    wrmsr(MSR_GS_BASE, percpu);
    wrmsr(MSR_KERNEL_GS_BASE, percpu);
}

/// Install the user TEB as GS base and the per-CPU area as KERNEL_GS_BASE.
/// Must be called from kernel mode with GS_BASE already pointing at this
/// CPU's per-CPU area. After this call the kernel must not use GS-relative
/// addressing until it enters the kernel through `syscall` (which swaps the
/// bases back).
pub fn set_user_gs(teb: u64) {
    let percpu = rdmsr(MSR_GS_BASE);
    wrmsr(MSR_GS_BASE, teb);
    wrmsr(MSR_KERNEL_GS_BASE, percpu);
}

/// Restore the kernel GS base (used when returning to kernel code).
/// Exported for arch-level use; `set_user_gs`/`set_next_user_gs` are the
/// primary entry points, so this is not called in normal operation.
#[allow(dead_code)]
pub fn set_kernel_gs(percpu: u64) {
    wrmsr(MSR_GS_BASE, percpu);
    wrmsr(MSR_KERNEL_GS_BASE, percpu);
}

/// Prepare the GS bases for the next thread before the syscall epilogue.
///
/// The syscall entry stub ends with `swapgs; sysretq`. In kernel mode
/// `GS_BASE` already holds this CPU's per-CPU area while `KERNEL_GS_BASE`
/// must hold the target thread's TEB, so the epilogue `swapgs` puts that TEB
/// into `GS_BASE` for user mode.
pub fn set_next_user_gs(teb: u64) {
    wrmsr(MSR_KERNEL_GS_BASE, teb);
}

/// Logical CPU index of the calling CPU, read from its per-CPU area.
///
/// Only valid in kernel mode with GS_BASE pointing at the per-CPU area:
/// syscall entry (after `swapgs`), ring-0 interrupt context or AP idle.
pub fn cpu_index() -> usize {
    let index: u64;
    // SAFETY: the caller guarantees GS_BASE is this CPU's per-CPU area; the
    // field at gs:16 is written once during that CPU's startup.
    unsafe {
        core::arch::asm!("mov {}, gs:[16]", out(reg) index, options(nomem, nostack, preserves_flags));
    }
    index as usize
}

/// Install the GS bases for a thread resumed through `iretq`.
///
/// The IRQ path has no `swapgs`, so `GS_BASE` must hold the user TEB and
/// `KERNEL_GS_BASE` the per-CPU area directly. Writing both is also correct
/// when returning to user mode from an idle loop that was entered through a
/// syscall, where `KERNEL_GS_BASE` still holds the previous thread's TEB.
pub fn set_irq_return_state(cpu: usize, teb: u64) {
    wrmsr(MSR_GS_BASE, teb);
    wrmsr(MSR_KERNEL_GS_BASE, per_cpu_addr(cpu));
}

#[unsafe(no_mangle)]
pub extern "C" fn syscall_dispatch(frame: *mut SyscallFrame) {
    // SAFETY: The syscall entry stub passes a pointer to the frame it built on
    // the kernel syscall stack; it stays valid for the duration of this call.
    let frame = unsafe { &mut *frame };
    crate::syscalls::dispatch(frame);
}
