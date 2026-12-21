//! USB subsystem: Universal Host Controller Interface (UHCI) driver.
//!
//! Shakilla currently supports USB 1.1 via the UHCI specification.
//! The UHCI controller is detected via PCI enumeration, initialized, and
//! polled for device connection events.

pub mod uhci;
pub mod uhci_interrupt;
pub mod uhci_iso;
pub mod uhci_transfer;
pub mod usb_device;
pub mod usb_descriptor;
pub mod hid;
pub mod uvc_defs;
pub mod uvc_descriptor;
pub mod uvc_parse;

pub use usb_device::usb_enumerate_devices;
pub use usb_device::usb_poll;
pub use uvc_parse::parse_uvc_configuration;

/// Initialize all USB subsystems.
pub fn usb_init() {
    crate::kprintln!("[USB] Initializing USB subsystem...");
    uhci::uhci_init();
    crate::kprintln!("[USB] USB initialization complete.");
}
