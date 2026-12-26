//! USB HID (Human Interface Device) driver.
//!
//! Implements USB HID class driver for keyboards and mice.
//! Parses HID report descriptors and processes input reports from HID devices.

#![allow(dead_code)] // Constants and structs for TASK-15 driver framework

use alloc::string::String;
use alloc::vec::Vec;

/// USB HID class code.
const USB_CLASS_HID: u8 = 0x03;

/// USB HID descriptor types.
const USB_DESCRIPTOR_HID: u8 = 0x21;
const USB_DESCRIPTOR_REPORT: u8 = 0x22;
const USB_DESCRIPTOR_PHYSICAL: u8 = 0x23;

/// USB HID requests.
const USB_REQ_GET_REPORT: u8 = 0x01;
const USB_REQ_GET_IDLE: u8 = 0x02;
const USB_REQ_GET_REPORT_DESCRIPTOR: u8 = 0x01;
const USB_REQ_SET_REPORT: u8 = 0x09;
const USB_REQ_SET_IDLE: u8 = 0x0A;
const USB_REQ_SET_REPORT_DESCRIPTOR: u8 = 0x09;

/// HID report types.
const USB_HID_REPORT_INPUT: u8 = 0x01;
const USB_HID_REPORT_OUTPUT: u8 = 0x02;
const USB_HID_REPORT_FEATURE: u8 = 0x03;

/// HID item types.
const USB_HID_ITEM_MAIN: u8 = 0x00;
const USB_HID_ITEM_GLOBAL: u8 = 0x01;
const USB_HID_ITEM_LOCAL: u8 = 0x02;
const USB_HID_ITEM_LONG: u8 = 0x03;

// HID main item tags.
const USB_HID_MAIN_INPUT: u8 = 0x08;
const USB_HID_MAIN_OUTPUT: u8 = 0x09;
const USB_HID_MAIN_COLLECTION: u8 = 0xA0;
const USB_HID_MAIN_END_COLLECTION: u8 = 0xC0;

// HID global item tags.
const USB_HID_GLOBAL_USAGE_PAGE: u8 = 0x04;
const USB_HID_GLOBAL_LOGICAL_MIN: u8 = 0x06;
const USB_HID_GLOBAL_LOGICAL_MAX: u8 = 0x07;
const USB_HID_GLOBAL_PHYSICAL_MIN: u8 = 0x08;
const USB_HID_GLOBAL_PHYSICAL_MAX: u8 = 0x09;
const USB_HID_GLOBAL_UNIT_EXPONENT: u8 = 0x0A;
const USB_HID_GLOBAL_UNIT: u8 = 0x0B;
const USB_HID_GLOBAL_REPORT_SIZE: u8 = 0x0C;
const USB_HID_GLOBAL_REPORT_ID: u8 = 0x0D;
const USB_HID_GLOBAL_REPORT_COUNT: u8 = 0x0A;
const USB_HID_GLOBAL_PUSH: u8 = 0x0A;
const USB_HID_GLOBAL_POP: u8 = 0x0B;

// HID local item tags.
const USB_HID_LOCAL_USAGE: u8 = 0x08;
const USB_HID_LOCAL_USAGE_MINIMUM: u8 = 0x09;
const USB_HID_LOCAL_USAGE_MAXIMUM: u8 = 0x0A;
const USB_HID_LOCAL_DESIGNATOR_INDEX: u8 = 0x08;
const USB_HID_LOCAL_DESIGNATOR_MINIMUM: u8 = 0x09;
const USB_HID_LOCAL_DESIGNATOR_MAXIMUM: u8 = 0x0A;
const USB_HID_LOCAL_STRING_INDEX: u8 = 0x08;
const USB_HID_LOCAL_STRING_MINIMUM: u8 = 0x09;
const USB_HID_LOCAL_STRING_MAXIMUM: u8 = 0x0A;
const USB_HID_LOCAL_DELIMITER: u8 = 0x0A;

// Usage page constants.
const USB_HID_USAGE_PAGE_GENERIC_DESKTOP: u16 = 0x01;
const USB_HID_USAGE_PAGE_KEYBOARD: u16 = 0x07;
const USB_HID_USAGE_PAGE_LEDS: u16 = 0x08;
const USB_HID_USAGE_PAGE_BUTTON: u16 = 0x09;

// Generic Desktop usage IDs.
const USB_HID_USAGE_POINTER: u16 = 0x01;
const USB_HID_USAGE_MOUSE: u16 = 0x02;
const USB_HID_USAGE_JOYSTICK: u16 = 0x04;
const USB_HID_USAGE_GAMEPAD: u16 = 0x05;
const USB_HID_USAGE_KEYBOARD: u16 = 0x06;
const USB_HID_USAGE_KEYPAD: u16 = 0x07;

/// One HID device attached to the system.
#[derive(Debug, Clone, Copy)]
pub struct HidDevice {
    /// Port number where device is attached.
    pub port: u8,
    /// Device address.
    pub address: u8,
    /// Interface number.
    pub interface_number: u8,
    /// HID interface protocol (1 = keyboard boot protocol, 2 = mouse).
    pub protocol: u8,
    /// Endpoint address for interrupt IN endpoint.
    pub endpoint_address: u8,
    /// Maximum interrupt IN packet size (wMaxPacketSize bits 10:0).
    pub max_packet_size: u16,
    /// Poll interval (milliseconds).
    pub interval: u8,
    /// Index into INTERRUPT_TRANSFERS table (for interrupt IN polling).
    pub interrupt_index: Option<usize>,
}

/// Maximum number of HID devices tracked by the stack.
pub const HID_MAX_DEVICES: usize = 4;
/// Global HID device list.
pub static mut HID_DEVICES: [Option<HidDevice>; HID_MAX_DEVICES] = [None; HID_MAX_DEVICES];
static mut HID_DEVICE_COUNT: u8 = 0;

/// Initialize HID subsystem.
pub fn hid_init() {
    crate::kprintln!("[USB HID] Initializing HID subsystem...");
    // HID devices are discovered during USB enumeration.
}

/// Scan USB devices for HID interfaces.
pub fn hid_enumerate_devices() {
    crate::kprintln!("[USB HID] Scanning for HID devices...");

    unsafe {
        for i in 0..HID_DEVICES.len() {
            if let Some(ref device) = HID_DEVICES[i] {
                crate::kprintln!(
                    "[USB HID] Device at port {}: address={}, port={}",
                    device.port, device.address, device.port
                );
            }
        }
    }
}

/// Process HID input report.
pub fn hid_process_input(device_index: usize, data: &[u8]) {
    unsafe {
        if let Some(device) = HID_DEVICES[device_index].as_mut() {
            hid_process_input_report(device, data);
        }
    }
}

/// Process HID input report.
fn hid_process_input_report(device: &mut HidDevice, report: &[u8]) {
    if report.is_empty() {
        return;
    }

    // The interface protocol distinguishes boot keyboards from mice. Reports
    // are not ambiguous by length alone: an 8-byte keyboard report is also
    // >= 3 bytes and used to be misread as a mouse report.
    match device.protocol {
        1 => {
            if report.len() >= 8 {
                process_keyboard_report(device, &report[..8]);
            }
        }
        2 => {
            if report.len() >= 3 {
                process_mouse_report(device, report);
            }
        }
        _ => {
            if report.len() >= 8 {
                process_keyboard_report(device, &report[..8]);
            } else if report.len() >= 3 {
                process_mouse_report(device, report);
            }
        }
    }
}

/// Process keyboard HID report.
fn process_keyboard_report(_device: &mut HidDevice, report: &[u8]) {
    // Standard keyboard report:
    // Byte 0: Modifier keys
    // Byte 1: Reserved
    // Bytes 2-7: Key codes (up to 6 simultaneous keys)

    let modifiers = report[0];
    let keys = &report[2..8];

    // Print modifier keys
    if modifiers & 0x01 != 0 { crate::kprintln!("[USB HID] Left Ctrl"); }
    if modifiers & 0x02 != 0 { crate::kprintln!("[USB HID] Left Shift"); }
    if modifiers & 0x04 != 0 { crate::kprintln!("[USB HID] Left Alt"); }
    if modifiers & 0x08 != 0 { crate::kprintln!("[USB HID] Left GUI"); }
    if modifiers & 0x10 != 0 { crate::kprintln!("[USB HID] Right Ctrl"); }
    if modifiers & 0x20 != 0 { crate::kprintln!("[USB HID] Right Shift"); }
    if modifiers & 0x40 != 0 { crate::kprintln!("[USB HID] Right Alt"); }
    if modifiers & 0x80 != 0 { crate::kprintln!("[USB HID] Right GUI"); }

    // Print key codes
    for &key_code in keys.iter() {
        if key_code == 0 {
            continue;
        }
        if let Some(key_char) = keycode_to_ascii(key_code, modifiers) {
            crate::kprintln!("[USB HID] Key: {} ({:#04x})", key_char as char, key_code);
        } else {
            crate::kprintln!("[USB HID] Key code: {:#04x} (unmapped)", key_code);
        }
    }
}

/// Process mouse HID report.
fn process_mouse_report(_device: &mut HidDevice, report: &[u8]) {
    // Standard mouse report:
    // Byte 0: Buttons (bit 0=left, bit 1=right, bit 2=middle)
    // Byte 1: X movement (signed)
    // Byte 2: Y movement (signed)
    // Byte 3: Wheel movement (signed, optional)

    let buttons = report[0];
    let x = report[1] as i8;
    let y = report[2] as i8;
    let wheel = if report.len() > 3 { report[3] as i8 } else { 0 };

    let mut buttons_str = String::new();
    if buttons & 0x01 != 0 { buttons_str += "Left "; }
    if buttons & 0x02 != 0 { buttons_str += "Right "; }
    if buttons & 0x04 != 0 { buttons_str += "Middle "; }

    crate::kprintln!(
        "[USB HID] Mouse: buttons={} x={} y={} wheel={}",
        buttons_str.trim(), x, y, wheel
    );
}

/// Convert USB HID key code to ASCII character.
fn keycode_to_ascii(keycode: u8, modifiers: u8) -> Option<char> {
    // Only handle alphanumeric keys for simplicity
    let shift = modifiers & 0x22 != 0; // Left or Right Shift

    match keycode {
        0x04 => Some(if shift { 'A' } else { 'a' }),
        0x05 => Some(if shift { 'B' } else { 'b' }),
        0x06 => Some(if shift { 'C' } else { 'c' }),
        0x07 => Some(if shift { 'D' } else { 'd' }),
        0x08 => Some(if shift { 'E' } else { 'e' }),
        0x09 => Some(if shift { 'F' } else { 'f' }),
        0x0A => Some(if shift { 'G' } else { 'g' }),
        0x0B => Some(if shift { 'H' } else { 'h' }),
        0x0C => Some(if shift { 'I' } else { 'i' }),
        0x0D => Some(if shift { 'J' } else { 'j' }),
        0x0E => Some(if shift { 'K' } else { 'k' }),
        0x0F => Some(if shift { 'L' } else { 'l' }),
        0x10 => Some(if shift { 'M' } else { 'm' }),
        0x11 => Some(if shift { 'N' } else { 'n' }),
        0x12 => Some(if shift { 'O' } else { 'o' }),
        0x13 => Some(if shift { 'P' } else { 'p' }),
        0x14 => Some(if shift { 'Q' } else { 'q' }),
        0x15 => Some(if shift { 'R' } else { 'r' }),
        0x16 => Some(if shift { 'S' } else { 's' }),
        0x17 => Some(if shift { 'T' } else { 't' }),
        0x18 => Some(if shift { 'U' } else { 'u' }),
        0x19 => Some(if shift { 'V' } else { 'v' }),
        0x1A => Some(if shift { 'W' } else { 'w' }),
        0x1B => Some(if shift { 'X' } else { 'x' }),
        0x1C => Some(if shift { 'Y' } else { 'y' }),
        0x1D => Some(if shift { 'Z' } else { 'z' }),
        0x1E => Some(if shift { '1' } else { '1' }),
        0x1F => Some(if shift { '2' } else { '2' }),
        0x20 => Some(if shift { '3' } else { '3' }),
        0x21 => Some(if shift { '4' } else { '4' }),
        0x22 => Some(if shift { '5' } else { '5' }),
        0x23 => Some(if shift { '6' } else { '6' }),
        0x24 => Some(if shift { '7' } else { '7' }),
        0x25 => Some(if shift { '8' } else { '8' }),
        0x26 => Some(if shift { '9' } else { '9' }),
        0x27 => Some(if shift { '0' } else { '0' }),
        0x28 => Some('\n'), // Enter/Return
        0x29 => Some('\x1b'), // Escape
        0x2A => Some(if shift { '_' } else { '_' }), // Backspace
        0x2B => Some('\t'), // Tab
        _ => None,
    }
}

/// Get list of HID devices.
pub fn hid_devices() -> Vec<HidDevice> {
    unsafe {
        HID_DEVICES.iter()
            .filter_map(|d| d.clone())
            .collect()
    }
}


