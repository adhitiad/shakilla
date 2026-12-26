// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Local APIC access and inter-processor interrupts.
//!
//! x2APIC (MSR-based) is preferred: it needs no MMIO mapping. When the CPU
//! lacks x2APIC the module falls back to xAPIC MMIO through the physical
//! memory window (the MADT supplies the base address). The 8259 PIC keeps
//! delivering device interrupts (LINT0/LINT1 stay in ExtINT/NMI virtual-wire
//! mode), so only the APIC's IPI, EOI and spurious-vector paths are used here.

use super::{cpuid, MAX_CPUS, rdmsr, wrmsr};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use spin::Mutex;

const MSR_IA32_APIC_BASE: u32 = 0x1B;
const APIC_BASE_ENABLE: u64 = 1 << 11;
const APIC_BASE_X2APIC: u64 = 1 << 10;
const APIC_BASE_ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

// Register offsets in xAPIC MMIO space; the x2APIC MSR is 0x800 + offset/16.
const REG_ID: u32 = 0x20;
const REG_TPR: u32 = 0x80;
const REG_EOI: u32 = 0xB0;
const REG_SVR: u32 = 0xF0;
const REG_ICR_LOW: u32 = 0x300;
const REG_ICR_HIGH: u32 = 0x310;

const SVR_ENABLE: u32 = 0x100;
const SPURIOUS_VECTOR: u32 = 0xFF;
const ICR_DELIVERY_PENDING: u32 = 1 << 12;
const ICR_LEVEL_ASSERT: u32 = 1 << 14;
const ICR_DELIVERY_INIT: u32 = 5 << 8;
const ICR_DELIVERY_STARTUP: u32 = 6 << 8;

/// One CPU's local APIC access path.
#[derive(Clone, Copy)]
struct LocalApic {
    x2apic: bool,
    /// MMIO base virtual address (xAPIC only).
    mmio: u64,
}

impl LocalApic {
    fn read(&self, reg: u32) -> u32 {
        if self.x2apic {
            rdmsr(0x800 + (reg >> 4)) as u32
        } else {
            // SAFETY: `mmio` maps the local APIC page; register offsets are
            // 16-byte aligned and within the 4 KiB page.
            unsafe { ((self.mmio + reg as u64) as *const u32).read_volatile() }
        }
    }

    fn write(&self, reg: u32, value: u32) {
        if self.x2apic {
            wrmsr(0x800 + (reg >> 4), value as u64);
        } else {
            // SAFETY: as in `read`; the APIC page accepts aligned 32-bit writes.
            unsafe { ((self.mmio + reg as u64) as *mut u32).write_volatile(value) }
        }
    }
}

/// Per-CPU local APIC access information, indexed by logical CPU number.
static APICS: [Mutex<Option<LocalApic>>; MAX_CPUS] =
    [const { Mutex::new(None) }; MAX_CPUS];
/// True once the BSP enabled its local APIC; APs consult it before using IPIs.
static APIC_READY: AtomicBool = AtomicBool::new(false);

/// Enable and configure the calling CPU's local APIC.
fn enable_local(madt_base: u64) -> Option<LocalApic> {
    let mut base = rdmsr(MSR_IA32_APIC_BASE);
    if base & APIC_BASE_ENABLE == 0 {
        base |= APIC_BASE_ENABLE;
        wrmsr(MSR_IA32_APIC_BASE, base);
    }

    // CPUID.1:ECX[21] advertises x2APIC.
    let x2apic_supported = cpuid(1, 0).2 & (1 << 21) != 0;
    let already_x2apic = base & APIC_BASE_X2APIC != 0;
    let x2apic = x2apic_supported || already_x2apic;
    if x2apic && !already_x2apic {
        wrmsr(MSR_IA32_APIC_BASE, base | APIC_BASE_X2APIC);
    }

    let mmio_addr = if madt_base != 0 {
        madt_base
    } else {
        base & APIC_BASE_ADDR_MASK
    };
    let apic = LocalApic {
        x2apic,
        mmio: crate::memory::frame::phys_to_virt(mmio_addr),
    };

    // Enable the APIC with the architectural spurious vector.
    apic.write(REG_SVR, SVR_ENABLE | SPURIOUS_VECTOR);
    // Task priority 0 so every interrupt is accepted.
    apic.write(REG_TPR, 0);
    Some(apic)
}

/// Initialize the bootstrap processor's local APIC. Returns false when no
/// APIC is usable, in which case the caller must stay single-CPU.
pub fn init(madt_base: u64) -> bool {
    match enable_local(madt_base) {
        Some(apic) => {
            *APICS[0].lock() = Some(apic);
            APIC_READY.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

/// Initialize an application processor's local APIC (its own MSRs/MMIO).
/// Stored per-CPU so that `eoi()` and IPI delivery on this CPU touch its own
/// APIC registers, not the BSP's (finding 7).
pub fn init_ap(cpu: usize, madt_base: u64) {
    if cpu < MAX_CPUS {
        if let Some(apic) = enable_local(madt_base) {
            *APICS[cpu].lock() = Some(apic);
        }
    }
}

/// This CPU's APIC ID (from the APIC ID register when available, else CPUID).
///
/// Reads hardware directly: on x2APIC the ID MSR is per-CPU; on xAPIC the
/// shared MMIO window always targets the local CPU's registers. Does not go
/// through `APICS` to avoid a circular dependency with `current_cpu()`.
pub fn id() -> u32 {
    // x2APIC: the ID register is a plain 32-bit MSR value.
    let base = rdmsr(MSR_IA32_APIC_BASE);
    if base & APIC_BASE_X2APIC != 0 {
        return rdmsr(0x800 + (REG_ID >> 4)) as u32;
    }
    // xAPIC: the ID lives in bits 24..32 of the MMIO register. The MMIO base
    // is shared across CPUs, so BSP's entry holds it for everyone.
    if let Some(apic) = APICS[0].lock().as_ref() {
        if !apic.x2apic {
            return apic.read(REG_ID) >> 24;
        }
    }
    super::acpi::bsp_apic_id() as u32
}

/// Send the end-of-interrupt to the calling CPU's local APIC.
pub fn eoi() {
    let cpu = current_cpu();
    if cpu < MAX_CPUS {
        if let Some(apic) = APICS[cpu].lock().as_ref() {
            apic.write(REG_EOI, 0);
        }
    }
}

fn send_raw(destination: u32, low: u32) {
    let cpu = current_cpu();
    let apic = if cpu < MAX_CPUS {
        match APICS[cpu].lock().as_ref() {
            Some(apic) => *apic,
            None => return,
        }
    } else {
        return;
    };
    if apic.x2apic {
        // ICR[63:32] is the whole destination field; MSR 0x831 mirrors it
        // verbatim (the <<24 layout is the xAPIC MMIO register only).
        wrmsr(0x800 + (REG_ICR_HIGH >> 4), destination as u64);
    } else {
        apic.write(REG_ICR_HIGH, destination << 24);
    }
    apic.write(REG_ICR_LOW, low);
    while apic.read(REG_ICR_LOW) & ICR_DELIVERY_PENDING != 0 {
        core::hint::spin_loop();
    }
}

/// Send an INIT IPI to `destination` and return whether an APIC was available.
pub fn send_init(destination: u32) -> bool {
    if !APIC_READY.load(Ordering::SeqCst) {
        return false;
    }
    send_raw(destination, ICR_DELIVERY_INIT | ICR_LEVEL_ASSERT);
    true
}

/// Send a fixed-delivery IPI carrying `vector` to `destination`.
pub fn send_fixed(destination: u32, vector: u8) -> bool {
    if !APIC_READY.load(Ordering::SeqCst) {
        return false;
    }
    send_raw(destination, vector as u32);
    true
}

/// Send a STARTUP (SIPI) IPI with `vector` (page number, entry at vector<<12).
pub fn send_startup(destination: u32, vector: u8) -> bool {
    if !APIC_READY.load(Ordering::SeqCst) {
        return false;
    }
    send_raw(
        destination,
        ICR_DELIVERY_STARTUP | ICR_LEVEL_ASSERT | vector as u32,
    );
    true
}

/// Logical CPU index by local APIC ID (`u8::MAX` = not a CPU of this system).
static CPU_OF_APIC: [AtomicU8; 256] = [const { AtomicU8::new(u8::MAX) }; 256];

/// Record the logical index of a started CPU so contexts without a usable GS
/// base (ring-3 interrupts carry the TEB in GS) can still identify their CPU.
pub fn register_cpu(apic_id: u32, cpu: usize) {
    if apic_id < 256 && cpu < super::MAX_CPUS {
        CPU_OF_APIC[apic_id as usize].store(cpu as u8, Ordering::SeqCst);
    }
}

/// Logical CPU index of the calling CPU, resolved from its local APIC ID.
/// Defaults to the bootstrap processor when the table has no entry.
pub fn current_cpu() -> usize {
    let id = id();
    if id < 256 {
        match CPU_OF_APIC[id as usize].load(Ordering::Relaxed) {
            u8::MAX => 0,
            index => index as usize,
        }
    } else {
        0
    }
}
