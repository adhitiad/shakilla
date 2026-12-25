// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! xHCI register offsets, bit definitions and MMIO access helpers.
//!
//! Offsets follow the xHCI 1.0 specification: capability registers start at
//! the BAR0 base, operational registers at `base + CAPLENGTH`, runtime
//! registers at `base + RTSOFF` and the doorbell array at `base + DBOFF`.
//! QEMU's `qemu-xhci` follows the same layout (CAPLENGTH 0x40, RTSOFF 0x1000,
//! DBOFF 0x2000).

use crate::memory::frame::phys_to_virt;

/// PCI class code: serial bus controller.
pub const XHCI_USB_CLASS: u8 = 0x0C;
/// PCI subclass: USB.
pub const XHCI_USB_SUBCLASS: u8 = 0x03;
/// PCI programming interface: xHCI (UHCI is 0x00, EHCI 0x20).
pub const XHCI_PROG_IF: u8 = 0x30;

// ---------------------------------------------------------------------------
// Capability registers (offset from BAR0 base)
// ---------------------------------------------------------------------------

pub const CAP_HCIVERSION: u64 = 0x00;
pub const CAP_HCSPARAMS1: u64 = 0x04;
pub const CAP_HCSPARAMS2: u64 = 0x08;
pub const CAP_HCSPARAMS3: u64 = 0x0C;
pub const CAP_HCCPARAMS: u64 = 0x10;
pub const CAP_DBOFF: u64 = 0x14;
pub const CAP_RTSOFF: u64 = 0x18;

/// CAPLENGTH mask of the HCIVERSION/CAPLENGTH register.
pub const CAPLENGTH_MASK: u32 = 0xFF;
/// HCSPARAMS1: maximum device slots (bits 7:0).
pub const HCS_MAX_SLOTS_MASK: u32 = 0xFF;
/// HCSPARAMS1: maximum root hub ports (bits 31:24).
pub const HCS_MAX_PORTS_SHIFT: u32 = 24;
/// HCCPARAMS: 64-bit addressing support (bit 0).
pub const HCC_64BIT_ADDR: u32 = 1 << 0;

// ---------------------------------------------------------------------------
// Operational registers (offset from the operational base)
// ---------------------------------------------------------------------------

pub const OP_USBCMD: u64 = 0x00;
pub const OP_USBSTS: u64 = 0x04;
pub const OP_PAGESIZE: u64 = 0x08;
pub const OP_CRCR_LOW: u64 = 0x18;
pub const OP_CRCR_HIGH: u64 = 0x1C;
pub const OP_DCBAAP_LOW: u64 = 0x30;
pub const OP_DCBAAP_HIGH: u64 = 0x34;
pub const OP_CONFIG: u64 = 0x38;
/// First root hub PORTSC register; each port occupies 16 bytes.
pub const OP_PORTSC_BASE: u64 = 0x400;
pub const OP_PORTSC_STRIDE: u64 = 0x10;

/// USBCMD: Run/Stop.
pub const USBCMD_RUN: u32 = 1 << 0;
/// USBCMD: Host Controller Reset (self-clearing).
pub const USBCMD_HCRST: u32 = 1 << 1;
/// USBCMD: Interrupter enable (not used; completions are polled).
#[allow(dead_code)]
pub const USBCMD_INTE: u32 = 1 << 2;

/// USBSTS: Host Controller Halted.
pub const USBSTS_HCH: u32 = 1 << 0;
/// USBSTS: Host System Error.
pub const USBSTS_HSE: u32 = 1 << 2;
/// USBSTS: Event Interrupt.
#[allow(dead_code)]
pub const USBSTS_EINT: u32 = 1 << 3;
/// USBSTS: Port Change Detect.
#[allow(dead_code)]
pub const USBSTS_PCD: u32 = 1 << 4;

// ---------------------------------------------------------------------------
// PORTSC bits (xHCI 1.0, figure 6-4)
// ---------------------------------------------------------------------------

pub const PORTSC_CCS: u32 = 1 << 0;
pub const PORTSC_PED: u32 = 1 << 1;
pub const PORTSC_PR: u32 = 1 << 4;
pub const PORTSC_SPEED_MASK: u32 = 0xF << 10;
pub const PORTSC_SPEED_SHIFT: u32 = 10;
pub const PORTSC_LWS: u32 = 1 << 16;
pub const PORTSC_CSC: u32 = 1 << 17;
pub const PORTSC_PEC: u32 = 1 << 18;
pub const PORTSC_WRC: u32 = 1 << 19;
pub const PORTSC_OCC: u32 = 1 << 20;
pub const PORTSC_PRC: u32 = 1 << 21;
pub const PORTSC_PLC: u32 = 1 << 22;
pub const PORTSC_WPR: u32 = 1 << 31;

/// Device Speed values (PORTSC bits 13:10), shared by the slot context.
pub const PORT_SPEED_FULL: u32 = 1;
#[allow(dead_code)]
pub const PORT_SPEED_LOW: u32 = 2;
#[allow(dead_code)]
pub const PORT_SPEED_HIGH: u32 = 3;
#[allow(dead_code)]
pub const PORT_SPEED_SUPER: u32 = 4;

// ---------------------------------------------------------------------------
// Runtime registers (offset from the runtime base)
//
// The first 0x20 bytes hold MFINDEX; interrupter `v` register blocks start at
// 0x20 + 0x20*v (QEMU and the xHCI spec both place interrupter 0 at +0x20).
// ---------------------------------------------------------------------------

pub const RT_MFINDEX: u64 = 0x00;
/// Offset of the first interrupter register block inside the runtime space.
pub const RT_INTR_BASE: u64 = 0x20;
pub const RT_INT_SIZE: u64 = 0x20;
/// Offset of IMAN inside one interrupter block.
pub const RT_IMAN: u64 = 0x00;
#[allow(dead_code)]
pub const RT_IMOD: u64 = 0x04;
pub const RT_ERSTSZ: u64 = 0x08;
pub const RT_ERSTBA_LOW: u64 = 0x10;
pub const RT_ERSTBA_HIGH: u64 = 0x14;
pub const RT_ERDP_LOW: u64 = 0x18;
pub const RT_ERDP_HIGH: u64 = 0x1C;
/// ERDP: Event Ring Pending Doorbell Bell (bit 3), QEMU-internal.
#[allow(dead_code)]
pub const ERDP_EHB: u32 = 1 << 3;

// ---------------------------------------------------------------------------
// Doorbell array (offset from the doorbell base)
// ---------------------------------------------------------------------------

/// Command ring doorbell (doorbell 0).
pub const DB_COMMAND: u64 = 0x00;
/// Slot doorbell stride: one 32-bit doorbell per slot.
pub const DB_SLOT_STRIDE: u64 = 0x04;

// ---------------------------------------------------------------------------
// MMIO access
// ---------------------------------------------------------------------------

/// Read a 32-bit MMIO register.
///
/// # Safety contract
/// `base` must be a physical MMIO base decoded from a PCI BAR and `offset`
/// must stay inside that window; the direct physical map is active.
pub fn read32(base: u64, offset: u64) -> u32 {
    // SAFETY: `base + offset` is inside the controller MMIO window granted by
    // the PCI BAR; volatile read of a device register.
    unsafe { core::ptr::read_volatile((phys_to_virt(base) + offset) as *const u32) }
}

/// Write a 32-bit MMIO register. See [`read32`] for the safety contract.
pub fn write32(base: u64, offset: u64, value: u32) {
    // SAFETY: as `read32`; volatile MMIO write.
    unsafe { core::ptr::write_volatile((phys_to_virt(base) + offset) as *mut u32, value) }
}

/// Read a 64-bit MMIO register as two 32-bit halves (little-endian order).
pub fn read64(base: u64, offset: u64) -> u64 {
    (read32(base, offset) as u64) | ((read32(base, offset + 4) as u64) << 32)
}

/// Write a 64-bit MMIO register as two 32-bit halves (little-endian order).
pub fn write64(base: u64, offset: u64, value: u64) {
    write32(base, offset, value as u32);
    write32(base, offset + 4, (value >> 32) as u32);
}

/// PORTSC offset of root hub port register `index` (0-based).
pub const fn portsc_offset(index: u8) -> u64 {
    OP_PORTSC_BASE + OP_PORTSC_STRIDE * index as u64
}

/// Interrupter `v` register block offset inside the runtime space.
pub const fn interrupter_offset(v: u8) -> u64 {
    RT_INTR_BASE + RT_INT_SIZE * v as u64
}