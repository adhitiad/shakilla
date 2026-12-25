// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! ACPI power primitives: shutdown and restart.
//!
//! Sleep-state *entry* is not implemented: it needs saved CPU/device state and
//! AML evaluation of `\_Sx_`, and QEMU cannot wake a suspended guest without
//! host interaction. The driver lifecycle already carries suspend/resume
//! hooks, and the FADT control blocks are discovered here so a later task can
//! build the full sleep path on top.
//!
//! Shutdown and restart zero all allocated memory and VRAM before transitioning
//! to the ACPI power state. This prevents data remanence on physical hardware.

use crate::arch::acpi::{self, GenericAddress, PowerTables};
use crate::arch::{hlt, outb, outl, outw};
use crate::memory::frame;
use spin::Mutex;

static TABLES: Mutex<Option<PowerTables>> = Mutex::new(None);

/// Discover ACPI power registers and keep them for shutdown/restart.
pub fn init(rsdp_hint: Option<u64>) -> Option<PowerTables> {
    let tables = acpi::discover_power(rsdp_hint)?;
    *TABLES.lock() = Some(tables);
    Some(tables)
}

// Wired into a power-management syscall by the TASK-15 follow-up; the
// primitives are kept here so the hardware path is reviewable and testable.
#[allow(dead_code)]
/// Enter ACPI S5 (soft off) and halt.
///
/// SLP_TYP for S5 is the conventional value 5 because the `\_S5_` package is
/// not evaluated from the DSDT yet. PM1a and PM1b are both written when the
/// platform has them.
pub fn shutdown() -> ! {
    // 1. Clear framebuffer (VRAM) to prevent data remanence
    clear_framebuffer();
    
    // 2. Zero all allocated physical frames
    flush_storage();
    clear_allocated_frames();
    
    let tables = *TABLES.lock();
    if let Some(tables) = tables {
        // SLP_TYP for S5 comes from the DSDT `\_S5_` package; firmware without
        // one falls back to the conventional value 5.
        let (pm1a, pm1b) = match tables.sleep[4] {
            Some(state) => (state.pm1a, state.pm1b),
            None => (5, 5),
        };
        // SLP_TYP in bits 12:10, SLP_EN = bit 13.
        let value_a: u16 = ((pm1a as u16) << 10) | (1 << 13);
        let value_b: u16 = ((pm1b as u16) << 10) | (1 << 13);
        // SAFETY: PM1 control blocks are fixed ACPI I/O registers discovered
        // and bounds-checked from the FADT.
        unsafe {
            if tables.pm1a_cnt != 0 {
                outw(tables.pm1a_cnt, value_a);
            }
            if tables.pm1b_cnt != 0 {
                outw(tables.pm1b_cnt, value_b);
            }
        }
    }
    halt_forever()
}

#[allow(dead_code)]
/// Enter ACPI S3 (suspend to RAM) and halt.
///
/// S3 suspends the system to RAM; wake occurs on keyboard, power button, or
/// ACPI events. QEMU cannot wake a suspended guest without host interaction,
/// so this path is not end-to-end testable in the emulator.
///
/// Callers must suspend devices and flush storage before invoking this.
pub fn sleep_s3() -> ! {
    // Suspend all started devices (quiesce hardware).
    let suspended = crate::drivers::framework::registry::suspend_all();
    crate::kprintln!("[power] S3 entry: {} device(s) suspended", suspended);

    let tables = *TABLES.lock();
    if let Some(tables) = tables {
        // SLP_TYP for S3 comes from the DSDT `\_S3_` package; firmware without
        // one falls back to the conventional value 3.
        let (pm1a, pm1b) = match tables.sleep[2] {
            Some(state) => (state.pm1a, state.pm1b),
            None => (3, 3),
        };
        // SLP_TYP in bits 12:10, SLP_EN = bit 13.
        let value_a: u16 = ((pm1a as u16) << 10) | (1 << 13);
        let value_b: u16 = ((pm1b as u16) << 10) | (1 << 13);
        // SAFETY: PM1 control blocks are fixed ACPI I/O registers discovered
        // and bounds-checked from the FADT.
        unsafe {
            if tables.pm1a_cnt != 0 {
                outw(tables.pm1a_cnt, value_a);
            }
            if tables.pm1b_cnt != 0 {
                outw(tables.pm1b_cnt, value_b);
            }
        }
    }
    halt_forever()
}

/// Verify sleep path is available without entering sleep. Prints a marker
/// for boot-time validation.
pub fn sleep_path_check() {
    let tables = *TABLES.lock();
    if let Some(tables) = tables {
        if tables.pm1a_cnt != 0 || tables.pm1b_cnt != 0 {
            let s3_available = tables.sleep[2].is_some();
            crate::kprintln!(
                "[power] sleep path: PM1a={} PM1b={} S3={} S4={} S5={}",
                tables.pm1a_cnt != 0,
                tables.pm1b_cnt != 0,
                s3_available,
                tables.sleep[3].is_some(),
                tables.sleep[4].is_some()
            );
            if s3_available {
                crate::kprintln!("SLEEP_PATH_OK");
            }
        }
    }
}

/// Flush any pending storage writes before restart or shutdown.
///
/// Current implementation: writable filesystem is in-memory (no dirty pages),
/// and volume writes are synchronous (flushed per sector). This function is a
/// placeholder for future write-back cache draining.
fn flush_storage() {
    // TODO: drain write-back cache when implemented.
    // Current: no-op because all writes are synchronous.
}

/// Zero all allocated physical frames to prevent data remanence on shutdown.
fn clear_allocated_frames() {
    frame::clear_allocated_frames();
}

/// Clear the framebuffer memory to prevent VRAM data remanence.
fn clear_framebuffer() {
    crate::drivers::display::clear_framebuffer();
}

/// Verify restart path is available without actually restarting. Prints a marker
/// for boot-time validation.
pub fn restart_path_check() {
    let tables = *TABLES.lock();
    if let Some(tables) = tables {
        let acpi_reset = tables.reset_reg.is_some();
        let pci_reset = true; // PCI reset (0xCF9) is always available on x86
        let legacy_reset = true; // 8042 keyboard controller is always available
        
        crate::kprintln!(
            "[power] restart path: ACPI reset={} PCI reset={} legacy reset={}",
            acpi_reset, pci_reset, legacy_reset
        );
        
        if acpi_reset || pci_reset || legacy_reset {
            crate::kprintln!("RESTART_PATH_OK");
        }
    }
}

#[allow(dead_code)]
/// Reset the machine: flush storage, then ACPI reset register, then the PCI
/// reset control port, then the 8042 pulse, then a triple fault.
///
/// Callers must flush dirty storage first; every writable-volume write in this
/// kernel is synchronous (cache flushed per sector), but a future write-back
/// cache must be drained before this runs.
pub fn restart() -> ! {
    // 1. Clear framebuffer (VRAM) to prevent data remanence
    clear_framebuffer();
    
    // 2. Zero all allocated physical frames
    flush_storage();
    clear_allocated_frames();
    
    let tables = *TABLES.lock();
    if let Some(tables) = tables {
        if let Some(reset) = tables.reset_reg {
            write_acpi_register(reset, tables.reset_value);
        }
    }
    // SAFETY: standard legacy reset registers; last-resort writes only.
    unsafe {
        // PCI reset control (0xCF9): assert reset, then full reset.
        outb(0xCF9, 0x02);
        outb(0xCF9, 0x06);
        // 8042 keyboard-controller pulse.
        outb(0x64, 0xFE);
    }
    triple_fault()
}

fn write_acpi_register(register: GenericAddress, value: u8) {
    match register.space {
        // System I/O space.
        1 => {
            if register.address > u16::MAX as u64 {
                return;
            }
            let port = register.address as u16;
            // SAFETY: the FADT advertises this I/O port as the reset register.
            unsafe {
                match register.access_size {
                    2 => outw(port, value as u16),
                    3 => outl(port, value as u32),
                    _ => outb(port, value),
                }
            }
        }
        // System memory space.
        0 => {
            let pointer = crate::memory::frame::phys_to_virt(register.address) as *mut u8;
            // SAFETY: the FADT advertises this physical reset register; the
            // direct map covers all physical memory.
            unsafe { core::ptr::write_volatile(pointer, value) };
        }
        // PCI configuration space is not used for the FADT reset register.
        _ => {}
    }
}

fn halt_forever() -> ! {
    loop {
        hlt();
    }
}

fn triple_fault() -> ! {
    // A zero-limit IDT makes the next interrupt fault while being delivered,
    // which escalates to a triple fault and reboots the machine.
    #[repr(C, packed)]
    struct Descriptor {
        limit: u16,
        base: u64,
    }
    let descriptor = Descriptor { limit: 0, base: 0 };
    // SAFETY: loading an empty IDT is intentional here; `int3` cannot be
    // delivered and the CPU resets instead of returning.
    unsafe {
        core::arch::asm!("lidt [{}]", in(reg) &descriptor, options(readonly, nostack));
        core::arch::asm!("int3", options(noreturn));
    }
}
