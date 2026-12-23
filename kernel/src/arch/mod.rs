//! Low-level x86_64 helpers: port I/O, MSRs, control registers.

pub mod acpi;
pub mod aml;
pub mod apic;
pub mod cpu;
pub mod fpu;
pub mod gdt;
pub mod idt;
pub mod interrupts;
pub mod msi;
pub mod pci;
pub mod smp;
pub mod syscall;
pub mod vector;

use core::arch::asm;

/// Maximum CPUs with per-CPU state (matches the MADT processor cap).
/// Logical CPU index 0 is always the bootstrap processor.
pub const MAX_CPUS: usize = 8;

/// Kernel code segment selector (GDT index 1).
pub const KERNEL_CS: u16 = 0x08;
/// Kernel data segment selector (GDT index 2).
pub const KERNEL_DS: u16 = 0x10;
/// User data segment selector (GDT index 3). Ring-3 selector is `0x1B`.
/// Exported for user-mode segment setup; not referenced directly in kernel code.
#[allow(dead_code)]
pub const USER_DS: u16 = 0x18;
/// User code segment selector (GDT index 4). Ring-3 selector is `0x23`.
/// Exported for user-mode segment setup; not referenced directly in kernel code.
#[allow(dead_code)]
pub const USER_CS: u16 = 0x20;
/// 64-bit TSS selector (GDT indices 5 and 6).
pub const TSS_SEL: u16 = 0x28;

pub const MSR_EFER: u32 = 0xC000_0080;
pub const MSR_STAR: u32 = 0xC000_0081;
pub const MSR_LSTAR: u32 = 0xC000_0082;
pub const MSR_FMASK: u32 = 0xC000_0084;
pub const MSR_GS_BASE: u32 = 0xC000_0101;
pub const MSR_KERNEL_GS_BASE: u32 = 0xC000_0102;

pub const EFER_SCE: u64 = 1 << 0;
pub const EFER_NXE: u64 = 1 << 11;

#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}

#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags));
    value
}

#[inline]
pub unsafe fn outw(port: u16, value: u16) {
    asm!("out dx, ax", in("dx") port, in("ax") value, options(nomem, nostack, preserves_flags));
}

#[inline]
pub unsafe fn inw(port: u16) -> u16 {
    let value: u16;
    asm!("in ax, dx", in("dx") port, out("ax") value, options(nomem, nostack, preserves_flags));
    value
}

#[inline]
pub unsafe fn outl(port: u16, value: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags));
}

#[inline]
pub unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags));
    value
}

/// CPUID leaf/subleaf result as `(EAX, EBX, ECX, EDX)`.
pub fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let (eax, ebx, ecx, edx): (u32, u32, u32, u32);
    let mut saved_rbx: u64 = 0;
    // SAFETY: CPUID has no side effects beyond writing its output registers.
    // LLVM reserves RBX, so it is saved to a stack slot and restored.
    unsafe {
        asm!(
            "mov [{slot}], rbx",
            "cpuid",
            "mov {ebx_out:e}, ebx",
            "mov rbx, [{slot}]",
            slot = in(reg) &mut saved_rbx,
            ebx_out = out(reg) ebx,
            inout("eax") leaf => eax,
            inout("ecx") subleaf => ecx,
            out("edx") edx,
        );
    }
    (eax, ebx, ecx, edx)
}

#[inline]
pub fn rdmsr(msr: u32) -> u64 {
    let (low, high): (u32, u32);
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags));
    }
    ((high as u64) << 32) | low as u64
}

#[inline]
pub fn wrmsr(msr: u32, value: u64) {
    unsafe {
        asm!(
            "wrmsr",
            in("ecx") msr,
            in("eax") value as u32,
            in("edx") (value >> 32) as u32,
            options(nomem, nostack, preserves_flags),
        );
    }
}

#[inline]
pub fn read_cr3() -> u64 {
    let value: u64;
    unsafe { asm!("mov {}, cr3", out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

/// Read the timestamp counter. Not serializing: use it around blocks of work
/// long enough that out-of-order execution noise is negligible.
#[inline]
pub fn rdtsc() -> u64 {
    let low: u32;
    let high: u32;
    unsafe {
        asm!("rdtsc", out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags));
    }
    ((high as u64) << 32) | low as u64
}

/// Serializing timestamp read: LFENCE retires prior instructions before the
/// counter is read, which removes most reordering noise from short
/// measurements. The TSC is still uncalibrated against wall time; cycles are
/// comparable within one run only.
#[inline]
pub fn rdtsc_ordered() -> u64 {
    let low: u32;
    let high: u32;
    unsafe {
        asm!(
            "lfence",
            "rdtsc",
            out("eax") low,
            out("edx") high,
            options(nostack, preserves_flags),
        );
    }
    ((high as u64) << 32) | low as u64
}

/// Read extended control register `index` (XCR0 = 0).
///
/// Only valid when CR4.OSXSAVE is set; callers check CPUID.1:ECX.OSXSAVE
/// (`arch::cpu::probe::Feature::Osxsave`) first.
#[inline]
pub fn xgetbv(index: u32) -> u64 {
    let (eax, edx): (u32, u32);
    // SAFETY: the caller guarantees CR4.OSXSAVE; XGETBV reads XCR[index]
    // without touching memory.
    unsafe {
        asm!(
            "xgetbv",
            in("ecx") index,
            out("eax") eax,
            out("edx") edx,
            options(nomem, nostack, preserves_flags),
        );
    }
    ((edx as u64) << 32) | eax as u64
}

/// Write to CR3 (page-table base). Exported for arch-level use; called via
/// `read_cr3`/`write_cr3` in address-space switching code paths.
#[allow(dead_code)]
#[inline]
pub unsafe fn write_cr3(value: u64) {
    asm!("mov cr3, {}", in(reg) value, options(nostack, preserves_flags));
}

#[inline]
pub unsafe fn read_cr2() -> u64 {
    let value: u64;
    asm!("mov {}, cr2", out(reg) value, options(nomem, nostack, preserves_flags));
    value
}

#[inline]
pub fn hlt() {
    unsafe { asm!("hlt", options(nomem, nostack, preserves_flags)) };
}

#[inline]
pub fn cli() {
    unsafe { asm!("cli", options(nomem, nostack, preserves_flags)) };
}

/// Pause instruction (spin-loop hint). Exported for arch-level use; not called
/// directly in kernel code paths (arch::hlt is used instead).
#[allow(dead_code)]
#[inline]
pub fn pause() {
    unsafe { asm!("pause", options(nomem, nostack, preserves_flags)) };
}

/// Invalidate the TLB entry for one virtual page in the current address space.
#[inline]
pub fn invlpg(va: u64) {
    unsafe {
        asm!("invlpg [{0}]", in(reg) va, options(nostack, preserves_flags));
    }
}

#[inline]
pub fn enable_nx_efer() {
    let efer = rdmsr(MSR_EFER);
    wrmsr(MSR_EFER, efer | EFER_NXE | EFER_SCE);
}

/// Enable x87/SSE for user mode: clear CR0.EM and CR0.TS, set CR0.MP and
/// CR4.OSFXSR/OSXMMEXCPT. x86_64 user code is compiled with SSE2 enabled, so
/// without this the very first `xorps`/`movaps` raises #UD.
#[inline]
pub fn enable_sse() {
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 &= !((1 << 2) | (1 << 3)); // clear EM, TS
        cr0 |= 1 << 1; // set MP
        asm!("mov cr0, {}", in(reg) cr0, options(nostack, preserves_flags));

        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        cr4 |= (1 << 9) | (1 << 10); // OSFXSR, OSXMMEXCPT
        asm!("mov cr4, {}", in(reg) cr4, options(nostack, preserves_flags));
    }
}

/// Send a byte to the POST diagnostic port (used for QEMU debug output).
/// Exported for arch-level debugging; not called in normal kernel code paths.
#[allow(dead_code)]
#[inline]
pub unsafe fn debugcon_byte(byte: u8) {
    outb(0x402, byte);
}
