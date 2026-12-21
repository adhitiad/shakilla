//! USB descriptor parsing.
//!
//! Parses USB device, configuration, interface, and endpoint descriptors
//! from raw bytes received from USB devices during enumeration.

use crate::usb::hid::{HidDevice, HID_DEVICES};
use crate::usb::uhci_interrupt::uhci_interrupt_init;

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
    if buf.len() < 18 {
        return Err("device descriptor too short");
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

    // Parse interfaces to find HID interfaces.
    let mut offset = 9;
    while offset + 7 < buf.len() {
        let b_length = buf[offset];
        let b_descriptor_type = buf[offset + 1];

        if b_descriptor_type == USB_DESCRIPTOR_INTERFACE {
            let b_interface_number = buf[offset + 2];
            let b_alternate_setting = buf[offset + 3];
            let b_num_endpoints = buf[offset + 4];
            let b_interface_class = buf[offset + 5];
            let b_interface_sub_class = buf[offset + 6];
            let b_interface_protocol = buf[offset + 7];

            if b_interface_class == USB_CLASS_HID {
                crate::kprintln!(
                    "[USB] Found HID interface: class={:#02x} subclass={:#06x} protocol={:#04x}",
                    b_interface_class, b_interface_sub_class, b_interface_protocol
                );

                // Create HID device entry with interrupt IN polling.
                let interrupt_index = uhci_interrupt_init(
                    device_address,
                    0x81, // Interrupt IN endpoint address (standard for HID)
                    8,    // Max packet size (standard for low/full-speed HID)
                    10,   // Poll interval (10 ms)
                ).ok();

                let hid_device = HidDevice {
                    port,
                    address: device_address,
                    interface_number: b_interface_number,
                    endpoint_address: 0x81,
                    max_packet_size: 8,
                    interval: 10,
                    interrupt_index,
                };

                unsafe {
                    for i in 0..HID_DEVICES.len() {
                        if HID_DEVICES[i].is_none() {
                            HID_DEVICES[i] = Some(hid_device);
                            break;
                        }
                    }
                }
            }
        }

        offset += b_length as usize;
        if b_length == 0 {
            break;
        }
    }

    Ok(())
}
