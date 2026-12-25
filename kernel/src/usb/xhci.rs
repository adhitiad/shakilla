// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).

//! USB xHCI (eXtensible Host Controller Interface) driver for USB 3.0.
//!
//! Implements xHCI 1.0+ host controller support:
//! - PCI enumeration and initialization  
//! - Command Ring (TRB - Transfer Request Blocks)
//! - Event Ring (TRB events and completions)
//!
//! Based on xHCI 1.0 specification.

#![allow(dead_code)] // Implementation in progress

use crate::drivers::framework::device::{Device, Match};
use crate::drivers::framework::driver::{Driver, DriverError};
use crate::drivers::framework::irq;
use crate::memory::frame::{phys_to_virt, PAGE_SIZE};

// PCI identifiers
pub const XHCI_USB_CLASS: u8 = 0x0C; // Serial Bus Controller
pub const XHCI_USB_SUBCLASS: u8 = 0x03; // USB  
pub const XHCI_PROG_IF: u8 = 0x30; // xHCI (EHCI is 0x20, UHCI is 0x00)

// Register offsets (from operational MMIO base)
const HCSPARAMS1: u32 = 0x04;
const USBSTS: u32 = 0x04; // Status register
const USBCMD: u32 = 0x00; // Command register (operational offset)
const CMDR: u32 = 0x40; // Command Ring Pointer  
const CRRS: u32 = 0x48; // Command Ring Running Segment Pointer
const ERSTP: u32 = 0x50; // Event Ring Starting Point
const ERSTS: u32 = 0x58; // Event Ring Segment Table Size

// USBCMD bits
const USBCMD_RUN: u32 = 1 << 0; // Run/Stop
const USBCMD_HCRST: u32 = 1 << 1; // Host Controller Reset

// USBSTS bits  
const USBSTS_HCH: u32 = 1 << 3; // Host Controller Halt

// Maximum values
const EVENT_RING_SIZE: usize = 256; // Event ring entries

/// Transfer Request Block (TRB) - 16 bytes each
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Trb {
    pub param: u64,
    pub status_ctrl: u32,
}

/// Event Ring Segment Table Entry
#[repr(C, align(64))]
pub struct ErstSegment {
    pub base: u64,
    pub len: u32,
    _reserved: u32,
}

/// One xHCI controller instance
pub struct XhciController {
    base: u64,
    max_slots: u8,
    irq: u8,
}

static mut XHCI_CONTROLLERS: [Option<XhciController>; 4] = [None, None, None, None];

/// xHCI driver implementing the Driver trait
pub struct XhciDriver;

impl Driver for XhciDriver {
    fn name(&self) -> &'static str { "xhci" }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: XHCI_USB_CLASS,
            subclass: XHCI_USB_SUBCLASS,
            prog_if: Some(XHCI_PROG_IF),
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        let (_base, len) = device.mmio_bar(0).ok_or(DriverError::NoDevice)?;
        if len >= 0x1000 { Ok(()) } else { Err(DriverError::Internal("MMIO too small")) }
    }

    fn start(&self, device: &Device) -> Result<(), DriverError> {
        let (base, _len) = device.mmio_bar(0).ok_or(DriverError::NoDevice)?;
        let irq = device.resources()
            .find_map(|r| if let crate::drivers::framework::device::Resource::Irq(i) = r { Some(i) } else { None })
            .ok_or(DriverError::NoDevice)?;

        let max_slots = read_hc_params1(base);

        // Allocate command and event rings (DMA-capable memory)
        let cmd_ring_phys = allocate_trb_ring(2 * PAGE_SIZE as usize)
            .map_err(|_| DriverError::NoDevice)?;
        let event_ring_phys = allocate_trb_ring(PAGE_SIZE as usize * EVENT_RING_SIZE)
            .map_err(|_| DriverError::NoDevice)?;

        // Reset controller
        mmio_write32(base, USBCMD, USBCMD_HCRST);
        wait_mmio32(base, USBCMD, USBCMD_HCRST, 0, 100_000);

        // Setup command ring pointers
        mmio_write64(base, CMDR, cmd_ring_phys);
        mmio_write64(base, CRRS, cmd_ring_phys);

        // Setup event ring segment
        let erst = phys_to_virt(event_ring_phys) as *mut ErstSegment;
        unsafe {
            (*erst).base = event_ring_phys;
            (*erst).len = EVENT_RING_SIZE as u32;
        }
        mmio_write64(base, ERSTP, event_ring_phys);
        mmio_write32(base, ERSTS, 1); // 1 segment

        // Configure interrupts - enable USB interrupt
        mmio_write16(base, 0x08, 1); // USBINTR bit 0

        // Register IRQ
        irq::register(irq, xhci_irq_handler).map_err(|_| DriverError::ResourceBusy)?;

        // Start controller  
        let cmd = mmio_read32(base, USBCMD);
        mmio_write32(base, USBCMD, cmd | USBCMD_RUN);

        // Store controller instance
        let slot = find_free_controller_slot()?;
        unsafe {
            XHCI_CONTROLLERS[slot] = Some(XhciController {
                base,
                max_slots,
                irq,
            });
        }

        crate::kprintln!("[USB] XHCI controller initialized: slots={}, irq={}", max_slots, irq);
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        for entry in unsafe { XHCI_CONTROLLERS.iter_mut() } {
            if let Some(ref mut ctrl) = entry {
                let cmd = mmio_read32(ctrl.base, USBCMD);
                mmio_write32(ctrl.base, USBCMD, cmd & !USBCMD_RUN);
                irq::unregister(ctrl.irq, xhci_irq_handler).ok();
            }
            *entry = None;
        }
        Ok(())
    }
}

// Register access helpers using direct pointer writes
#[inline]
fn mmio_read32(base: u64, offset: u32) -> u32 {
    unsafe { *(phys_to_virt(base + offset as u64) as *const u32) }
}

#[inline]
fn mmio_read16(base: u64, offset: u32) -> u16 {
    unsafe { *(phys_to_virt(base + offset as u64) as *const u16) }
}

#[inline]
fn mmio_write32(base: u64, offset: u32, value: u32) {
    unsafe { *(phys_to_virt(base + offset as u64) as *mut u32) = value; }
}

#[inline]
fn mmio_write16(base: u64, offset: u32, value: u16) {
    unsafe { *(phys_to_virt(base + offset as u64) as *mut u16) = value; }
}

#[inline]
fn mmio_write64(base: u64, offset: u32, value: u64) {
    unsafe { *(phys_to_virt(base + offset as u64) as *mut u64) = value; }
}

fn wait_mmio32(base: u64, offset: u32, mask: u32, expected: u32, mut count: usize) {
    while count > 0 {
        if (mmio_read32(base, offset) & mask) == expected {
            return;
        }
        count -= 1;
        crate::arch::pause();
    }
}

fn read_hc_params1(base: u64) -> u8 {
    let params1 = mmio_read32(base, HCSPARAMS1);
    ((params1 >> 12) & 0xFF) as u8 // Max Ports
}

fn xhci_irq_handler() -> bool {
    let op_base = get_controller_mmio();
    if op_base == 0 { return false; }
    
    let status = mmio_read32(op_base, USBSTS);
    
    // Clear interrupt status bits (write 1 to clear)
    if status != 0 {
        mmio_write32(op_base, USBSTS, status);
    }
    
    // Return true if this interrupt was for us
    status != 0
}

fn get_controller_mmio() -> u64 {
    unsafe {
        XHCI_CONTROLLERS.iter()
            .find(|c| c.is_some())
            .and_then(|c| c.as_ref())
            .map(|c| c.base)
            .unwrap_or(0)
    }
}

fn find_free_controller_slot() -> Result<usize, DriverError> {
    Ok(unsafe {
        XHCI_CONTROLLERS.iter().position(|c| c.is_none()).ok_or(DriverError::ResourceBusy)?
    })
}

fn allocate_trb_ring(size: usize) -> Result<u64, &'static str> {
    crate::memory::frame::reserve_contiguous(size / PAGE_SIZE as usize)
        .ok_or("xHCI: out of memory for rings")
}

/// Initialize xHCI controller (called from usb_init).
pub fn xhci_init() {
    // USB 3.0 controller will be enumerated via PCI and matched by driver framework
    // during driver initialization phase. xHCI init here is a placeholder for
    // any subsystem-level initialization.
    crate::kprintln!("[USB] xHCI: driver ready for PCIe enumeration");
}

/// Return the first initialized xHCI controller, if any.
pub fn xhci_controller() -> Option<&'static XhciController> {
    unsafe {
        XHCI_CONTROLLERS.iter()
            .find(|c| c.is_some())
            .and_then(|c| c.as_ref())
    }
}