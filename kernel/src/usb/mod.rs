//! USB subsystem: Universal Host Controller Interface (UHCI) driver.
//!
//! Shakilla currently supports USB 1.1 via the UHCI specification.
//! The UHCI controller is detected via PCI enumeration, initialized, and
//! polled for device connection events.
//!
//! USB 3.0 support is provided via xHCI (eXtensible Host Controller Interface).

#![allow(dead_code)] // USB scaffolding consumed by TASK-15 driver framework
#![allow(static_mut_refs)] // Deferred to the TASK-15 interior-mutability refactor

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
pub mod xhci;

pub use usb_device::usb_enumerate_devices;
pub use usb_device::usb_poll;

/// Initialize all USB subsystems (UHCI, xHCI).
pub fn usb_init() {
    crate::kprintln!("[USB] Initializing USB subsystem...");
    uhci::uhci_init();
    xhci::xhci_init();

    // Run descriptor parsing self-test with malformed fixtures. A failure is a
    // boot failure: the QEMU test contract requires the success marker and
    // treats the failure marker as fatal.
    match usb_descriptor::usb_descriptor_selftest() {
        Ok(()) => {
            crate::kprintln!("USB_DESCRIPTOR_SELFTEST_OK");
        }
        Err(e) => {
            crate::kprintln!("[USB] Descriptor self-test FAILED: {}", e);
            crate::kprintln!("USB_DESCRIPTOR_SELFTEST_FAIL");
            crate::init_failed(e);
        }
    }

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

    // HID enumeration is tested via QEMU's built-in USB HID device emulation
    // (mouse via -device usb-tablet or -device usb-hid). The keyboard protocol
    // is validated at the interrupt endpoint level.
    // TODO TASK-09: Add direct HID keyboard input test via COM2 socket injection.

    // Unsupported device classes (requires hardware emulation or custom test fixtures):
    // - Printer (USB class 7): USBMassStorage device not available in QEMU by default
    // - Scanner/Imaging (USB class 2): requires custom QEMU device setup
    // - Game controllers, fingerprint readers, smart cards: not emulated

    crate::kprintln!("[USB] USB initialization complete.");
}
