//! Interrupt Descriptor Table setup.

use super::KERNEL_CS;
use core::mem::size_of;

#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    _zero: u32,
}

impl IdtEntry {
    const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            _zero: 0,
        }
    }

    fn set(&mut self, handler: u64, ist: u8) {
        self.offset_low = handler as u16;
        self.selector = KERNEL_CS;
        self.ist = ist & 0x7;
        self.type_attr = 0x8E; // present, DPL0, 64-bit interrupt gate (clears IF)
        self.offset_mid = (handler >> 16) as u16;
        self.offset_high = (handler >> 32) as u32;
        self._zero = 0;
    }
}

#[repr(C, align(16))]
struct Idt([IdtEntry; 256]);

static mut IDT: Idt = Idt([IdtEntry::missing(); 256]);

/// Load the IDT with exception, IRQ and dynamic MSI stubs.
pub fn init() {
    unsafe {
        let idt = core::ptr::addr_of_mut!(IDT);
        for vector in (0..48).chain([64, 255]).chain(0x50..0x60) {
            // Double fault uses IST1 so a stack overflow still has a valid stack.
            let ist = if vector == 8 { 1 } else { 0 };
            (*idt).0[vector].set(super::interrupts::stub_address(vector), ist);
        }
    }
    load();
}

/// Load the shared IDT on the calling CPU. Application processors call this
/// after entering long mode; the table itself is kernel-global.
pub fn load() {
    let idtr = DescriptorTablePointer {
        limit: (size_of::<Idt>() - 1) as u16,
        base: core::ptr::addr_of!(IDT) as u64,
    };
    // SAFETY: `IDT` is a fully initialized 256-entry table with live stubs for
    // the exception, IRQ, IPI, spurious and dynamic MSI vectors, and `idtr`
    // points at it.
    unsafe {
        core::arch::asm!("lidt [{0}]", in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}
