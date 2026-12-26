//! USB descriptor parsing.
//!
//! Parses USB device, configuration, interface, and endpoint descriptors
//! from raw bytes received from USB devices during enumeration.

#![allow(dead_code)] // Constants for TASK-15 driver framework

use crate::usb::hid::{HidDevice, HID_DEVICES};
use crate::usb::uhci_interrupt::uhci_interrupt_init;
use crate::usb::xhci::is_xhci_address;

// USB descriptor types.
pub(crate) const USB_DESCRIPTOR_DEVICE: u8 = 0x01;
pub(crate) const USB_DESCRIPTOR_CONFIGURATION: u8 = 0x02;
const USB_DESCRIPTOR_STRING: u8 = 0x03;
const USB_DESCRIPTOR_INTERFACE: u8 = 0x04;
pub(crate) const USB_DESCRIPTOR_ENDPOINT: u8 = 0x05;
const USB_DESCRIPTOR_DEVICE_QUALIFIER: u8 = 0x06;
const USB_DESCRIPTOR_OTHER_SPEED_CONFIG: u8 = 0x07;
const USB_DESCRIPTOR_INTERFACE_POWER: u8 = 0x08;
const USB_DESCRIPTOR_OTG: u8 = 0x09;
const USB_DESCRIPTOR_DEBUG: u8 = 0x0A;
const USB_DESCRIPTOR_INTERFACE_ASSOCIATION: u8 = 0x0B;
const USB_DESCRIPTOR_SECURITY: u8 = 0x0D;
const USB_DESCRIPTOR_KEY: u8 = 0x0E;
const USB_DESCRIPTOR_ENCRYPTION_TYPE: u8 = 0x0F;
const USB_DESCRIPTOR_BOS: u8 = 0x0F;
const USB_DESCRIPTOR_DEVICE_CAPABILITY: u8 = 0x09;

// USB class codes.
pub const USB_CLASS_HID: u8 = 0x03;

// Endpoint descriptor transfer type (bmAttributes bits 1:0) and direction.
const USB_ENDPOINT_XFER_INT: u8 = 0x03;
const USB_ENDPOINT_DIR_IN: u8 = 0x80;
/// wMaxPacketSize bits 10:0 carry the maximum packet size.
const USB_MAX_PACKET_MASK: u16 = 0x07FF;

/// USB Device Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DeviceDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub bcd_usb: u16,
    pub b_device_class: u8,
    pub b_device_sub_class: u8,
    pub b_device_protocol: u8,
    pub b_max_packet_size0: u8,
    pub id_vendor: u16,
    pub id_product: u16,
    pub bcd_device: u16,
    pub i_manufacturer: u8,
    pub i_product: u8,
    pub i_serial_number: u8,
    pub b_num_configurations: u8,
}

/// USB Configuration Descriptor.
#[repr(C)]
#[derive(Debug, Clone)]
pub struct ConfigurationDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub w_total_length: u16,
    pub b_num_interfaces: u8,
    pub b_configuration_value: u8,
    pub i_configuration: u8,
    pub bm_attributes: u8,
    pub b_max_power: u8,
}

/// USB Interface Descriptor.
#[repr(C)]
#[derive(Debug, Clone)]
pub struct InterfaceDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_interface_number: u8,
    pub b_alternate_setting: u8,
    pub b_num_endpoints: u8,
    pub b_interface_class: u8,
    pub b_interface_sub_class: u8,
    pub b_interface_protocol: u8,
    pub i_interface: u8,
}

/// USB Endpoint Descriptor.
#[repr(C)]
#[derive(Debug, Clone)]
pub struct EndpointDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_endpoint_address: u8,
    pub bm_attributes: u8,
    pub w_max_packet_size: u16,
    pub b_interval: u8,
}

/// Parse a USB device descriptor from raw bytes.
pub(crate) fn parse_device_descriptor(buf: &[u8]) -> Result<DeviceDescriptor, &'static str> {
    // USB device descriptor must be at least 18 bytes (standard size).
    if buf.len() < 18 {
        return Err("device descriptor too short");
    }
    // Verify bLength field indicates at least 18 bytes (per USB spec).
    let b_length = buf[0];
    if b_length < 18 {
        return Err("device descriptor too short");
    }
    // Verify bDescriptorType is USB_DT_DEVICE (0x01).
    let b_descriptor_type = buf[1];
    if b_descriptor_type != 0x01 {
        return Err("invalid device descriptor type");
    }
    Ok(DeviceDescriptor {
        b_length: buf[0],
        b_descriptor_type: buf[1],
        bcd_usb: u16::from_le_bytes([buf[2], buf[3]]),
        b_device_class: buf[4],
        b_device_sub_class: buf[5],
        b_device_protocol: buf[6],
        b_max_packet_size0: buf[7],
        id_vendor: u16::from_le_bytes([buf[8], buf[9]]),
        id_product: u16::from_le_bytes([buf[10], buf[11]]),
        bcd_device: u16::from_le_bytes([buf[12], buf[13]]),
        i_manufacturer: buf[14],
        i_product: buf[15],
        i_serial_number: buf[16],
        b_num_configurations: buf[17],
    })
}

/// Parse a USB configuration descriptor from raw bytes.
pub(crate) fn parse_configuration_descriptor(
    buf: &[u8],
    port: u8,
    device_address: u8,
) -> Result<(), &'static str> {
    if buf.len() < 9 {
        return Err("configuration descriptor too short");
    }

    let desc = ConfigurationDescriptor {
        b_length: buf[0],
        b_descriptor_type: buf[1],
        w_total_length: u16::from_le_bytes([buf[2], buf[3]]),
        b_num_interfaces: buf[4],
        b_configuration_value: buf[5],
        i_configuration: buf[6],
        bm_attributes: buf[7],
        b_max_power: buf[8],
    };

    crate::kprintln!(
        "[USB] Configuration: {} interfaces, {} bytes total",
        desc.b_num_interfaces, desc.w_total_length
    );

    // Parse interfaces and their endpoint descriptors to find HID interrupt
    // IN endpoints. `hid_interface` holds (interface number, protocol) while
    // walking the descriptor set that belongs to the current HID interface.
    let mut hid_interface: Option<(u8, u8)> = None;
    let mut offset = 9;
    while offset + 2 <= buf.len() {
        let b_length = buf[offset] as usize;
        if b_length < 2 || offset + b_length > buf.len() {
            break;
        }
        let b_descriptor_type = buf[offset + 1];

        if b_descriptor_type == USB_DESCRIPTOR_INTERFACE && b_length >= 9 {
            let b_interface_number = buf[offset + 2];
            let b_interface_class = buf[offset + 5];
            let b_interface_sub_class = buf[offset + 6];
            let b_interface_protocol = buf[offset + 7];

            hid_interface = if b_interface_class == USB_CLASS_HID {
                crate::kprintln!(
                    "[USB] Found HID interface: class={:#02x} subclass={:#06x} protocol={:#04x}",
                    b_interface_class, b_interface_sub_class, b_interface_protocol
                );
                Some((b_interface_number, b_interface_protocol))
            } else {
                None
            };
        } else if b_descriptor_type == USB_DESCRIPTOR_ENDPOINT && b_length >= 7 {
            if let Some((interface_number, protocol)) = hid_interface {
                let endpoint_address = buf[offset + 2];
                let attributes = buf[offset + 3];
                let max_packet =
                    u16::from_le_bytes([buf[offset + 4], buf[offset + 5]]) & USB_MAX_PACKET_MASK;
                let interval = buf[offset + 6];

                if attributes & 0x03 == USB_ENDPOINT_XFER_INT
                    && endpoint_address & USB_ENDPOINT_DIR_IN != 0
                    && max_packet > 0
                {
                    if let Some(hid_index) = free_hid_slot() {
                        // UHCI interrupt transfers are scheduled on the UHCI
                        // frame list at parse time. xHCI endpoints need a
                        // Configure Endpoint command and are added after the
                        // parse returns, while enumeration owns the
                        // controller borrow.
                        let interrupt_index = if is_xhci_address(device_address) {
                            None
                        } else {
                            uhci_interrupt_init(
                                device_address,
                                endpoint_address,
                                max_packet.min(u8::MAX as u16) as u8,
                                interval,
                            )
                            .ok()
                        };
                        let hid_device = HidDevice {
                            port,
                            address: device_address,
                            interface_number,
                            protocol,
                            endpoint_address,
                            max_packet_size: max_packet,
                            interval,
                            interrupt_index,
                        };
                        // SAFETY: single-CPU boot path; `hid_index` was found
                        // free above and is written once.
                        unsafe {
                            HID_DEVICES[hid_index] = Some(hid_device);
                        }
                    } else {
                        crate::kprintln!("[USB] No free HID device slot");
                    }
                    hid_interface = None;
                }
            }
        }

        offset += b_length;
    }

    Ok(())
}

/// Return the first empty slot in the global HID device table.
fn free_hid_slot() -> Option<usize> {
    // SAFETY: single-CPU boot path; only inspects entries for None.
    unsafe { (0..HID_DEVICES.len()).find(|&i| HID_DEVICES[i].is_none()) }
}

// ---------------------------------------------------------------------------
// USB Descriptor Parsing Tests (malformed fixtures for verification)
// ---------------------------------------------------------------------------

/// Malformed device descriptor fixtures for testing error paths.
/// Each entry: (name, buffer, expected_error).
pub(crate) static MALFORMED_DEVICE_DESCRIPTORS: &[(&str, &[u8], &str)] = &[
    (
        "empty",
        &[],
        "device descriptor too short",
    ),
    (
        "too_short_8_bytes",
        &[0x12, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x40], // only first 8 bytes, bLength=0x12 needs 18
        "device descriptor too short",
    ),
    (
        "zero_length",
        &[0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        "device descriptor too short",
    ),
    (
        "invalid_length_0x10",
        &[
            0x10, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x40,
            0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0,
            0x00, 0x00, 0x00, 0x00, // 16 bytes instead of 18
        ],
        "device descriptor too short",
    ),
];

/// Malformed configuration descriptor fixtures for testing parsing edge cases.
pub(crate) static MALFORMED_CONFIG_DESCRIPTORS: &[(&str, &[u8], &str)] = &[
    (
        "empty",
        &[],
        "configuration descriptor too short",
    ),
    (
        "header_only_truncated",
        &[0x09, 0x02, 0x12, 0x00, 0x01, 0x01, 0x80, 0x32], // missing wTotalLength high byte
        "configuration descriptor too short",
    ),
];

/// Self-test for descriptor parsing (called during USB initialization).
pub(crate) fn usb_descriptor_selftest() -> Result<(), &'static str> {
    crate::kprintln!("[USB] Running descriptor parsing self-test...");

    // Test malformed device descriptors.
    for (name, buf, expected_err) in MALFORMED_DEVICE_DESCRIPTORS {
        match parse_device_descriptor(buf) {
            Err(e) if e == *expected_err => { /* expected */ }
            Err(e) => {
                crate::kprintln!(
                    "[USB] Device descriptor '{}': unexpected error: {}",
                    name, e
                );
                return Err("device descriptor parsing self-test failed");
            }
            Ok(_) => {
                crate::kprintln!("[USB] Device descriptor '{}': expected error but parsed OK", name);
                return Err("device descriptor parsing self-test failed");
            }
        }
    }

    // Test malformed configuration descriptors.
    for (name, buf, expected_err) in MALFORMED_CONFIG_DESCRIPTORS {
        match parse_configuration_descriptor(buf, 0, 0) {
            Err(e) if e == *expected_err => { /* expected */ }
            Err(e) => {
                crate::kprintln!(
                    "[USB] Config descriptor '{}': unexpected error: {}",
                    name, e
                );
                return Err("config descriptor parsing self-test failed");
            }
            Ok(()) => {
                crate::kprintln!("[USB] Config descriptor '{}': expected error but parsed OK", name);
                return Err("config descriptor parsing self-test failed");
            }
        }
    }

    crate::kprintln!("[USB] Descriptor parsing self-test passed.");
    Ok(())
}