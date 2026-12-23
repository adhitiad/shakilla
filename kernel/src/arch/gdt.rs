// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! GDT and TSS setup.
//!
//! Layout (x86_64 long mode):
//!   0x00 null
//!   0x08 kernel code (64-bit)
//!   0x10 kernel data
//!   0x18 user data   (SYSRET SS = STAR[63:48] + 8)
//!   0x20 user code   (SYSRET CS = STAR[63:48] + 16)
//!   0x28 64-bit TSS (16-byte descriptor spanning indices 5 and 6)
//!
//! Every CPU owns a GDT/TSS pair because the TSS holds the ring-0 stacks
//! (RSP0 for interrupts from user mode, IST1 for double faults) and those must
//! be private to the CPU. The layout is identical; only the TSS base differs.

use super::{inb, outb, KERNEL_CS, MAX_CPUS, TSS_SEL};
use core::mem::size_of;
use core::ptr::addr_of_mut;

#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

#[repr(C, align(16))]
struct Gdt([u64; 7]);

const GDT_TEMPLATE: [u64; 7] = [
    0,
    0x00AF_9A00_0000_FFFF, // 0x08 kernel code: present, DPL0, code, exec/read, long mode
    0x00CF_9200_0000_FFFF, // 0x10 kernel data: present, DPL0, data, read/write
    0x00CF_F200_0000_FFFF, // 0x18 user data:   present, DPL3, data, read/write
    0x00AF_FA00_0000_FFFF, // 0x20 user code:   present, DPL3, code, exec/read, long mode
    0, 0,                  // 0x28 TSS descriptor (filled in per CPU at init)
];

/// 64-bit Task State Segment (104 bytes, packed layout as defined by the CPU).
#[repr(C, packed)]
pub struct TaskStateSegment {
    _reserved0: u32,
    /// Privilege-stack table: RSP0..RSP2. RSP0 is the ring-0 stack used on
    /// interrupts from user mode.
    pub rsp: [u64; 3],
    _reserved1: u64,
    /// Interrupt stack table 1..7. IST1 is used for the double-fault handler.
    pub ist: [u64; 7],
    _reserved2: u64,
    _reserved3: u16,
    pub iomap_base: u16,
}

impl TaskStateSegment {
    const fn new() -> Self {
        Self {
            _reserved0: 0,
            rsp: [0; 3],
            _reserved1: 0,
            ist: [0; 7],
            _reserved2: 0,
            _reserved3: 0,
            iomap_base: size_of::<Self>() as u16,
        }
    }
}

#[repr(align(16))]
struct AlignedStack<const N: usize>([u8; N]);

/// Per-CPU descriptor tables and the stacks the TSS points at.
#[repr(C, align(16))]
struct CpuTables {
    gdt: Gdt,
    tss: TaskStateSegment,
    /// Stack used for interrupts and exceptions taken while running user code.
    irq_stack: AlignedStack<{ 64 * 1024 }>,
    /// Dedicated stack for the double-fault handler (IST1).
    df_stack: AlignedStack<{ 16 * 1024 }>,
}

impl CpuTables {
    const fn new() -> Self {
        Self {
            gdt: Gdt(GDT_TEMPLATE),
            tss: TaskStateSegment::new(),
            irq_stack: AlignedStack([0; 64 * 1024]),
            df_stack: AlignedStack([0; 16 * 1024]),
        }
    }
}

static mut CPU_TABLES: [CpuTables; MAX_CPUS] = [const { CpuTables::new() }; MAX_CPUS];

fn stack_top<const N: usize>(stack: *const AlignedStack<N>) -> u64 {
    stack as u64 + N as u64
}

/// Initialize the calling CPU's GDT, TSS and segment registers.
///
/// `cpu` is the logical CPU index (0 = bootstrap processor). Each CPU must call
/// this for itself before any interrupt from user mode can occur on it.
pub fn init(cpu: usize) {
    // SAFETY: `CPU_TABLES[cpu]` is this CPU's private slot, initialized once by
    // this CPU before use; raw pointers avoid aliasing references to it.
    unsafe {
        let tables = addr_of_mut!(CPU_TABLES[cpu]);
        let tss = addr_of_mut!((*tables).tss);
        (*tss).rsp[0] = stack_top(core::ptr::addr_of!((*tables).irq_stack));
        (*tss).ist[0] = stack_top(core::ptr::addr_of!((*tables).df_stack));
        (*tss).iomap_base = size_of::<TaskStateSegment>() as u16;

        let base = tss as u64;
        let limit = (size_of::<TaskStateSegment>() - 1) as u64;
        let low = (limit & 0xFFFF)
            | ((base & 0xFF_FFFF) << 16)
            | (0x89u64 << 40) // present, DPL0, type 9 = available 64-bit TSS
            | (((limit >> 16) & 0xF) << 48)
            | (((base >> 24) & 0xFF) << 56);
        let high = base >> 32;

        let gdt = addr_of_mut!((*tables).gdt);
        (*gdt).0[5] = low;
        (*gdt).0[6] = high;

        let gdtr = DescriptorTablePointer {
            limit: (size_of::<Gdt>() - 1) as u16,
            base: gdt as u64,
        };

        // Load GDT, then far-return to reload CS, then reload data segments.
        core::arch::asm!(
            "lgdt [{gdtr}]",
            "push {kcs}",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            "mov ax, 0x10", // KERNEL_DS
            "mov ds, ax",
            "mov es, ax",
            "mov ss, ax",
            "xor eax, eax",
            "mov fs, ax",
            "mov gs, ax",
            gdtr = in(reg) &gdtr,
            kcs = in(reg) KERNEL_CS as u64,
            out("rax") _,
            options(nostack),
        );

        core::arch::asm!("ltr {0:x}", in(reg) TSS_SEL, options(nomem, nostack, preserves_flags));
    }
}

/// Update the ring-0 stack used when an interrupt arrives from user mode.
/// Exported for arch-level use; the IDT uses IST for double faults and RSP0
/// for other exceptions, so this is not called in normal operation.
#[allow(dead_code)]
pub unsafe fn set_irq_stack(cpu: usize, top: u64) {
    let tss = addr_of_mut!(CPU_TABLES[cpu].tss);
    // SAFETY: the caller provides a valid stack top for this CPU's TSS.
    unsafe {
        (*tss).rsp[0] = top;
    }
}

/// Dummy keyboard controller access used to flush pending input during early boot.
/// Exported for arch-level use; input is handled via IRQ1 in `input.rs`, so
/// this is not called in normal operation.
#[allow(dead_code)]
pub unsafe fn poll_keyboard() -> u8 {
    // Status port 0x64 bit 0 indicates data available.
    if inb(0x64) & 1 != 0 {
        inb(0x60)
    } else {
        0
    }
}

/// Write to port 0x80 (POST delay port) to pace legacy I/O.
pub unsafe fn io_wait() {
    outb(0x80, 0);
}
