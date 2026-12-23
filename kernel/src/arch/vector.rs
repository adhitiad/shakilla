// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Dynamic interrupt vectors for MSI/MSI-X.
//!
//! Vectors `0x50..0x5F` have IDT stubs (installed by `arch::idt`) and one
//! handler slot each. Registration happens at boot with interrupts disabled;
//! the dispatcher copies the handler out before calling it, then acknowledges
//! the local APIC (never the 8259 PIC).

use spin::Mutex;

/// First dynamically allocatable interrupt vector.
pub const VECTOR_BASE: u8 = 0x50;
/// Number of dynamic vectors backed by IDT stubs.
pub const VECTOR_COUNT: usize = 16;

/// One handler slot per dynamic vector.
type HandlerTable = [Option<fn()>; VECTOR_COUNT];

static HANDLERS: Mutex<HandlerTable> = Mutex::new([None; VECTOR_COUNT]);
/// Allocate a dynamic vector for `handler`. Returns the vector number.
pub fn allocate_vector(handler: fn()) -> Option<u8> {
    let mut handlers = HANDLERS.lock();
    for (index, slot) in handlers.iter_mut().enumerate() {
        if slot.is_none() {
            *slot = Some(handler);
            return Some(VECTOR_BASE + index as u8);
        }
    }
    None
}

/// Release a dynamic vector.
pub fn free_vector(vector: u8) {
    if let Some(index) = vector.checked_sub(VECTOR_BASE) {
        if let Some(slot) = HANDLERS.lock().get_mut(index as usize) {
            *slot = None;
        }
    }
}

/// Whether `vector` belongs to the dynamic range.
pub fn is_dynamic(vector: u8) -> bool {
    (VECTOR_BASE..VECTOR_BASE + VECTOR_COUNT as u8).contains(&vector)
}

/// Run the handler of a dynamic vector and acknowledge the local APIC.
pub fn dispatch_dynamic(vector: u8) {
    let handler = vector
        .checked_sub(VECTOR_BASE)
        .and_then(|index| HANDLERS.lock().get(index as usize).copied().flatten());
    if let Some(handler) = handler {
        handler();
    }
    crate::arch::apic::eoi();
}

/// Idle for one interrupt with the caller's interrupt state preserved.
///
/// `sti` delays interrupt recognition by one instruction, so an interrupt is
/// accepted between `sti` and `hlt` even when it is already pending; the saved
/// flags restore the caller's IF afterwards.
pub fn idle_once() {
    // SAFETY: bounded idle; the 100 Hz PIT (or any pending interrupt) wakes
    // the CPU within 10 ms and popfq restores the caller's flags.
    unsafe {
        core::arch::asm!("pushfq", "sti", "hlt", "popfq");
    }
}
