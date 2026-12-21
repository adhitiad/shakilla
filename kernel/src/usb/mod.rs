//! USB subsystem: Universal Host Controller Interface (UHCI) driver.
//!
//! Shakilla currently supports USB 1.1 via the UHCI specification.
//! The UHCI controller is detected via PCI enumeration, initialized, and
//! polled for device connection events.

pub mod uhci;
mod uhci_pci;
pub mod uhci_interrupt;
pub mod uhci_iso;
pub mod uhci_transfer;
pub mod usb_device;
pub mod usb_descriptor;
pub mod hid;
pub mod jpeg;
pub(crate) mod jpeg_selftest;
pub(crate) mod jpeg_selftest_data;
pub mod uvc_bmp;
pub mod uvc_consumer;
pub mod uvc_defs;
pub mod uvc_descriptor;
pub mod uvc_decoder;
pub mod uvc_frame_buffer;
pub mod uvc_negotiate;
pub(crate) mod uvc_negotiate_selftest;
pub mod uvc_parse;
pub mod uvc_payload;
pub mod uvc_selftest;
pub mod uvc_stream;

pub use usb_device::usb_enumerate_devices;
pub use usb_device::usb_poll;
pub use uvc_parse::parse_uvc_configuration;
pub use uvc_stream::{config_contains_uvc, uvc_start_stream, uvc_stream_active};

/// Initialize all USB subsystems.
pub fn usb_init() {
    crate::kprintln!("[USB] Initializing USB subsystem...");
    uhci::uhci_init();

    // QEMU has no UVC camera, so prove the descriptor/assembly path with a
    // synthetic configuration and payload packets.
    match uvc_selftest::uvc_self_test() {
        Ok(()) => {
            crate::kprintln!("UVC_SELFTEST_OK");
            crate::kprintln!("UVC_NEGOTIATE_OK");
            crate::kprintln!("UVC_CONSUMER_OK");
        }
        Err(e) => crate::kprintln!("[UVC] Self-test FAILED: {}", e),
    }

    crate::kprintln!("[USB] USB initialization complete.");
}
