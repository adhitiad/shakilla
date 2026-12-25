// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Adapters that bring the existing drivers under the lifecycle contract.
//!
//! The adapters do not rewrite the subsystems they wrap: VGA and PS/2 are
//! initialized here (their old boot-order calls are gone), while UHCI and the
//! ATA PIO disk are adopted after their legacy owners initialized them. The
//! support matrix records which hardware is framework-owned and which is
//! legacy-owned.

use super::device::{Device, Match, Resource};
use super::driver::{Driver, DriverError};
use super::irq;
use super::registry;
use crate::arch::interrupts;
use core::sync::atomic::Ordering;

/// IRQ line of the PS/2 keyboard controller.
const PS2_IRQ: u8 = 1;
/// I/O port carrying PS/2 controller data (scancodes on IRQ1).
const PS2_DATA_PORT: u16 = 0x60;
/// Legacy ATA primary channel command block.
const ATA_PRIMARY_IO: u16 = 0x1F0;
/// VGA text buffer and CRTC index port.
const VGA_TEXT_BUFFER: u64 = 0xB_8000;
const VGA_CRTC_INDEX: u16 = 0x3D4;

/// Register platform devices that are not discoverable on a bus.
pub fn register_devices() {
    let _ = registry::register_device(
        Device::platform("vga-text")
            .with_resource(Resource::Mmio {
                bar: 0,
                base: VGA_TEXT_BUFFER,
                len: 0x8000,
            })
            .with_resource(Resource::IoPort {
                bar: 0,
                base: VGA_CRTC_INDEX,
                len: 2,
            }),
    );
    let _ = registry::register_device(
        Device::platform("ps2-keyboard")
            .with_resource(Resource::IoPort {
                bar: 0,
                base: PS2_DATA_PORT,
                len: 1,
            })
            .with_resource(Resource::IoPort {
                bar: 0,
                base: 0x64,
                len: 1,
            })
            .with_resource(Resource::Irq(PS2_IRQ)),
    );
    let _ = registry::register_device(
        Device::platform("ata-primary")
            .with_resource(Resource::IoPort {
                bar: 0,
                base: ATA_PRIMARY_IO,
                len: 8,
            })
            .with_resource(Resource::Irq(14)),
    );
}

/// Register the adapter drivers.
pub fn register_drivers() {
    let _ = registry::register_driver(&VGA_TEXT);
    let _ = registry::register_driver(&PS2_KEYBOARD);
    let _ = registry::register_driver(&ATA_PRIMARY);
    let _ = registry::register_driver(&UHCI);
    let _ = registry::register_driver(&XHCI);
}

static VGA_TEXT: VgaTextDriver = VgaTextDriver;

struct VgaTextDriver;

impl Driver for VgaTextDriver {
    fn name(&self) -> &'static str {
        "vga-text"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::Platform("vga-text"))
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.has_mmio(VGA_TEXT_BUFFER) && device.has_io_port(VGA_CRTC_INDEX) {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        crate::drivers::vga::init();
        Ok(())
    }
}

static PS2_KEYBOARD: Ps2KeyboardDriver = Ps2KeyboardDriver;

struct Ps2KeyboardDriver;

impl Driver for Ps2KeyboardDriver {
    fn name(&self) -> &'static str {
        "ps2-keyboard"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::Platform("ps2-keyboard"))
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.has_io_port(PS2_DATA_PORT) && device.has_irq(PS2_IRQ) {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        crate::input::init();
        irq::register(PS2_IRQ, keyboard_irq).map_err(|_| DriverError::ResourceBusy)
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        irq::unregister(PS2_IRQ, keyboard_irq).map_err(|_| DriverError::Internal("irq-not-registered"))
    }
}

/// IRQ1 handler: read the scancode so the controller can raise the next
/// interrupt, publish it for diagnostics and translate it. The keyboard
/// always belongs to this handler.
fn keyboard_irq() -> bool {
    // SAFETY: fixed PS/2 data port, read in IRQ1 context only.
    let scancode = unsafe { crate::arch::inb(PS2_DATA_PORT) };
    interrupts::LAST_SCANCODE.store(scancode as u64, Ordering::Relaxed);
    crate::input::irq1(scancode);
    true
}

static ATA_PRIMARY: AtaPrimaryDriver = AtaPrimaryDriver;

struct AtaPrimaryDriver;

impl Driver for AtaPrimaryDriver {
    fn name(&self) -> &'static str {
        "ata-pio"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::Platform("ata-primary"))
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if !device.has_io_port(ATA_PRIMARY_IO) {
            return Err(DriverError::NoDevice);
        }
        let mut disk = crate::drivers::block::AtaPio::new();
        disk.init().map_err(|error| match error {
            crate::drivers::block::BlockError::NotReady => DriverError::NoDevice,
            crate::drivers::block::BlockError::Timeout => DriverError::Timeout,
            crate::drivers::block::BlockError::DeviceError
            | crate::drivers::block::BlockError::DataError => DriverError::BusError,
            crate::drivers::block::BlockError::OutOfRange => DriverError::Internal("out-of-range"),
        })
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        // The filesystem volume owns the live AtaPio instance
        // (`fs::volume::Volume::init`). Unifying that instance with the
        // registry is the block-layer work of TASK-18; until then the
        // framework tracks the device lifecycle and the matrix marks it
        // legacy-owned.
        Ok(())
    }
}

static UHCI: UhciDriver = UhciDriver;

struct UhciDriver;

impl Driver for UhciDriver {
    fn name(&self) -> &'static str {
        "uhci"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: 0x0C,
            subclass: 0x03,
            prog_if: Some(0x00),
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device
            .resources()
            .any(|resource| matches!(resource, Resource::IoPort { .. }))
        {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        // `usb::usb_init` owns the controller (USB 1.1 stack, HID, UVC); the
        // adapter verifies that the controller it was discovered for really
        // came up instead of pretending to initialize it again.
        if crate::usb::uhci::uhci_controller().is_some() {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }
}

static XHCI: XhciDriver = XhciDriver;

struct XhciDriver;

impl Driver for XhciDriver {
    fn name(&self) -> &'static str { "xhci" }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: crate::usb::xhci::XHCI_USB_CLASS,
            subclass: crate::usb::xhci::XHCI_USB_SUBCLASS,
            prog_if: Some(crate::usb::xhci::XHCI_PROG_IF),
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        let (_base, len) = device.mmio_bar(0).ok_or(DriverError::NoDevice)?;
        if len >= 0x1000 { Ok(()) } else { Err(DriverError::Internal("MMIO too small")) }
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        // xHCI controller discovered via PCI enumeration and initialized
        // by usb::xhci_init. The adapter verifies initialization succeeded.
        if crate::usb::xhci::xhci_controller().is_some() {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }
}
