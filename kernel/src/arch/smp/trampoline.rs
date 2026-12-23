// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Real-mode trampoline used to start application processors.
//!
//! The blob is copied to [`TRAMPOLINE_BASE`] (below 1 MiB), its data fields are
//! patched, and the AP is started with a SIPI. It walks 16-bit real mode ->
//! 32-bit protected mode -> PAE + long mode on the kernel PML4 -> a 64-bit
//! entry that calls the Rust AP entry with a private stack.
//!
//! The blob is position-dependent: it runs at `TRAMPOLINE_BASE`, so every
//! reference is folded to a constant offset from `ap_trampoline_start` plus
//! that base (the kernel is linked as PIE and its own addresses are much
//! larger).

use crate::memory::frame::phys_to_virt;
use core::arch::global_asm;

/// Real-mode trampoline page. Below 1 MiB, which the frame allocator reserves.
pub(super) const TRAMPOLINE_BASE: u64 = 0x8000;
/// SIPI vector: the AP starts at CS = vector << 8, IP = 0.
pub(super) const TRAMPOLINE_VECTOR: u8 = (TRAMPOLINE_BASE >> 12) as u8;

extern "C" {
    static ap_trampoline_start: u8;
    static ap_trampoline_end: u8;
    static mut ap_data_cr3: u64;
    static mut ap_data_stack: u64;
    static mut ap_data_entry: u64;
    static mut ap_data_cpu: u64;
    static ap_virt_imm: u64;
}

// AP_TRAMPOLINE_BASE must match the Rust constant above.
global_asm!(
    r#"
.set AP_TRAMPOLINE_BASE, 0x8000

# The blob is copied to an 8-aligned page (0x8000); aligning its start keeps
# every `.quad` data field 8-aligned at the destination too.
.balign 16
.global ap_trampoline_start
.code16
ap_trampoline_start:
    jmp ap_real_start

.balign 8
.global ap_data_cr3
ap_data_cr3: .quad 0
.global ap_data_stack
ap_data_stack: .quad 0
.global ap_data_entry
ap_data_entry: .quad 0
.global ap_data_cpu
ap_data_cpu: .quad 0

# Field offsets are absolute constants by now: both labels are defined in this
# section, and LLVM's assembler only accepts one symbol per memory operand.
.set AP_OFF_CR3,   ap_data_cr3   - ap_trampoline_start
.set AP_OFF_STACK, ap_data_stack - ap_trampoline_start
.set AP_OFF_ENTRY, ap_data_entry - ap_trampoline_start
.set AP_OFF_CPU,   ap_data_cpu   - ap_trampoline_start

# Temporary GDT used between real mode and long mode.
.balign 16
ap_gdt:
    .quad 0
    .quad 0x00CF9A000000FFFF   # 0x08: 32-bit code
    .quad 0x00CF92000000FFFF   # 0x10: 32-bit data
    .quad 0x00AF9A000000FFFF   # 0x18: 64-bit code
ap_gdt_end:
ap_gdt_ptr:
    .word ap_gdt_end - ap_gdt - 1
    .long AP_TRAMPOLINE_BASE + (ap_gdt - ap_trampoline_start)
# DS already has base 0x8000 in real mode, so the lgdt operand is the
# blob-relative offset only (adding the base again would double it).
.set AP_GDT_PTR_OFF, ap_gdt_ptr - ap_trampoline_start

ap_real_start:
    cli
    # DS/ES/SS = 0x0800 so blob offsets resolve inside the trampoline page.
    mov ax, 0x0800
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov sp, 0x0F00
    lgdt [AP_GDT_PTR_OFF]

    # Enter 32-bit protected mode.
    mov eax, cr0
    or eax, 1
    mov cr0, eax
    # Far jump 0x08:ap_pm_entry, encoded explicitly (16-bit far jump).
    .byte 0xEA
    .word AP_TRAMPOLINE_BASE + (ap_pm_entry - ap_trampoline_start)
    .word 0x08

.code32
ap_pm_entry:
    mov ax, 0x10
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov fs, ax
    mov gs, ax

    mov ebx, AP_TRAMPOLINE_BASE

    # Enable PAE.
    mov eax, cr4
    or eax, 0x20
    mov cr4, eax

    # Load the kernel PML4 root (must be below 4 GiB: CR3 is 32-bit here).
    mov eax, [ebx + AP_OFF_CR3]
    mov cr3, eax

    # Enable long mode (EFER.LME) and no-execute support (EFER.NXE). NXE must
    # be on before the AP reads the direct map: the bootloader's mappings use
    # NX bits, which are reserved while NXE is clear.
    mov ecx, 0xC0000080
    rdmsr
    or eax, 0x900
    wrmsr

    # Enable paging.
    mov eax, cr0
    or eax, 0x80000000
    mov cr0, eax

    # Far jump 0x18:ap_lm_entry (32-bit far jump into the 64-bit segment).
    .byte 0xEA
    .long AP_TRAMPOLINE_BASE + (ap_lm_entry - ap_trampoline_start)
    .word 0x18

.code64
ap_lm_entry:
    mov ax, 0x10
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov fs, ax
    mov gs, ax

    # rax = virtual address of this page; the immediate is patched by the BSP.
    .byte 0x48, 0xB8
.global ap_virt_imm
ap_virt_imm:
    .quad 0

    mov rsp, [rax + AP_OFF_STACK]
    mov rcx, [rax + AP_OFF_ENTRY]
    mov rdi, [rax + AP_OFF_CPU]
    xor ebp, ebp
    call rcx

2:  cli
    hlt
    jmp 2b

.global ap_trampoline_end
ap_trampoline_end:
"#
);

/// Offset of a trampoline symbol from the blob start.
fn trampoline_offset(symbol: *const u8) -> u64 {
    // Both symbols are labels in the same assembly block; taking their
    // addresses does not read memory.
    symbol as u64 - core::ptr::addr_of!(ap_trampoline_start) as u64
}

/// Patch one 64-bit trampoline data field (through the physical window).
///
/// # Safety
///
/// `symbol` must be one of the `ap_data_*`/`ap_virt_imm` labels.
unsafe fn write_field(symbol: *const u8, value: u64) {
    let address = TRAMPOLINE_BASE + trampoline_offset(symbol);
    let slot = phys_to_virt(address) as *mut u64;
    // The `movabs` immediate sits right after its two opcode bytes, so it is
    // not 8-byte aligned; x86 allows unaligned stores and a fence follows
    // before the AP is started.
    // SAFETY: the trampoline page is mapped writable in the physical window
    // and the field is a full 8-byte slot.
    unsafe { slot.write_unaligned(value) };
}

/// Publish the private stack top for the next AP.
pub(super) fn set_stack(stack_top: u64) {
    // SAFETY: `ap_data_stack` is a trampoline data field.
    unsafe { write_field(core::ptr::addr_of!(ap_data_stack).cast::<u8>(), stack_top) };
}

/// Publish the logical CPU index for the next AP.
pub(super) fn set_cpu(cpu: u64) {
    // SAFETY: `ap_data_cpu` is a trampoline data field.
    unsafe { write_field(core::ptr::addr_of!(ap_data_cpu).cast::<u8>(), cpu) };
}

/// Make the trampoline page executable and addressable after the APs enable
/// paging: the boot address space gets a one-page identity mapping at
/// `TRAMPOLINE_BASE`, and the BSP switches to that space.
///
/// Returns the (possibly new) PML4 root in use on success.
pub(super) fn identity_map_trampoline() -> Option<u64> {
    use crate::memory::paging::{AddressSpace, ADDR_MASK, PAGE_WRITABLE};
    let boot_root = crate::arch::read_cr3() & ADDR_MASK;
    let space = AddressSpace::new(boot_root)?;
    // Executable and writable: the AP fetches code from this page and the
    // real-mode stack lives at its top. No PAGE_NX.
    // Identity: virtual TRAMPOLINE_BASE must reach the same physical page the
    // trampoline was copied to, so map the existing frame instead of a new one.
    space
        .map_page(TRAMPOLINE_BASE, TRAMPOLINE_BASE, PAGE_WRITABLE)
        .ok()?;
    // SAFETY: the new root shares every supervisor PML4 entry with the boot
    // root, so kernel code, stacks and the direct map stay valid, plus the
    // identity page for the trampoline. `AddressSpace` is a copyable handle
    // (no Drop), so the tables stay live while the root is active.
    unsafe { crate::arch::write_cr3(space.root) };
    Some(space.root)
}

/// Copy the trampoline to its page and patch the constant fields.
pub(super) fn prepare_trampoline(cr3: u64) -> bool {
    // SAFETY: the blob is a contiguous range of kernel text; the destination
    // page is reserved low memory mapped through the physical window.
    unsafe {
        let start = core::ptr::addr_of!(ap_trampoline_start);
        let end = core::ptr::addr_of!(ap_trampoline_end);
        let length = end as u64 - start as u64;
        if length > 0x0E00 {
            return false;
        }
        core::ptr::copy_nonoverlapping(
            start,
            phys_to_virt(TRAMPOLINE_BASE) as *mut u8,
            length as usize,
        );
        write_field(core::ptr::addr_of!(ap_data_cr3).cast::<u8>(), cr3);
        write_field(
            core::ptr::addr_of!(ap_data_entry).cast::<u8>(),
            super::ap_entry as *const () as u64,
        );
        write_field(
            core::ptr::addr_of!(ap_virt_imm).cast::<u8>(),
            phys_to_virt(TRAMPOLINE_BASE),
        );
    }
    true
}
