//! PCI bus enumeration and configuration space access.
//!
//! Uses PCI Configuration Mechanism #1:
//!   CONFIG_ADDR port = 0xCF8 (32-bit write)
//!   CONFIG_DATA port = 0xCFC (32-bit read/write)
//!
//! To access a register, write:
//!   0x80000000 | (bus << 16) | (device << 11) | (function << 8) | (offset & 0xFC)
//! to CONFIG_ADDR, then read/write CONFIG_DATA.

#![allow(unused)] // Constants for future PCI features

use crate::arch::{inl, outl};

const PCI_CONFIG_ADDR: u16 = 0xCF8;
const PCI_CONFIG_DATA: u16 = 0xCFC;

pub const PCI_REG_VENDOR_ID: u16 = 0x00;
pub const PCI_REG_DEVICE_ID: u16 = 0x02;
pub const PCI_REG_COMMAND: u16 = 0x04;
pub const PCI_REG_STATUS: u16 = 0x06;
pub const PCI_REG_REVISION_ID: u16 = 0x08;
pub const PCI_REG_PROG_IF: u16 = 0x09;
pub const PCI_REG_SUBCLASS: u16 = 0x0A;
pub const PCI_REG_BASE_CLASS: u16 = 0x0B;
pub const PCI_REG_HEADER_TYPE: u16 = 0x0E;
pub const PCI_REG_BAR0: u16 = 0x10;

pub const PCI_COMMAND_IO_SPACE: u16 = 0x0001;
pub const PCI_COMMAND_MEMORY_SPACE: u16 = 0x0002;
pub const PCI_COMMAND_BUS_MASTER: u16 = 0x0004;

pub const HEADER_TYPE_MULTIFUNC: u8 = 0x80;

#[repr(u16)]
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum PciBaseClass {
    Unclassified = 0x00,
    MassStorageController = 0x01,
    NetworkController = 0x02,
    DisplayController = 0x03,
    MultimediaController = 0x04,
    MemoryController = 0x05,
    BridgeDevice = 0x06,
    SimpleCommunicationController = 0x07,
    BaseSystemPeripheral = 0x08,
    InputDeviceController = 0x09,
    DockingStation = 0x0A,
    Processor = 0x0B,
    SerialBusController = 0x0C,
    WirelessController = 0x0D,
    IntelligentIOController = 0x0E,
    SatelliteCommunicationController = 0x0F,
    EncryptionController = 0x10,
    SignalProcessingController = 0x11,
    ProcessingAccelerator = 0x12,
    NonEssentialInstrumentation = 0x13,
    Coprocessor = 0x40,
    UnassignedClass = 0xFF,
}

/// Read a 32-bit value from PCI configuration space.
fn pci_read_dword(bus: u8, device: u8, function: u8, offset: u16) -> u32 {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(PCI_CONFIG_ADDR, address);
        inl(PCI_CONFIG_DATA)
    }
}

/// Write a 32-bit value to PCI configuration space.
fn pci_write_dword(bus: u8, device: u8, function: u8, offset: u16, value: u32) {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(PCI_CONFIG_ADDR, address);
        outl(PCI_CONFIG_DATA, value);
    }
}

/// Read a 16-bit value from PCI configuration space.
fn pci_read_word(bus: u8, device: u8, function: u8, offset: u16) -> u16 {
    let value = pci_read_dword(bus, device, function, offset & !0x02);
    if offset & 0x02 != 0 {
        (value >> 16) as u16
    } else {
        value as u16
    }
}

/// Write a 16-bit value to PCI configuration space.
fn pci_write_word(bus: u8, device: u8, function: u8, offset: u16, value: u16) {
    let current = pci_read_dword(bus, device, function, offset & !0x02);
    let new_value = if offset & 0x02 != 0 {
        (current & 0x0000FFFF) | ((value as u32) << 16)
    } else {
        (current & 0xFFFF0000) | (value as u32)
    };
    pci_write_dword(bus, device, function, offset & !0x02, new_value);
}

/// Read an 8-bit value from PCI configuration space.
fn pci_read_byte(bus: u8, device: u8, function: u8, offset: u16) -> u8 {
    let value = pci_read_dword(bus, device, function, offset & !0x03);
    let shift = (offset & 0x03) * 8;
    (value >> shift) as u8
}

/// Enable bus mastering and memory space access for a PCI device.
fn pci_enable_bus_master(bus: u8, device: u8, function: u8) {
    let command = pci_read_word(bus, device, function, PCI_REG_COMMAND);
    let new_command = command | PCI_COMMAND_MEMORY_SPACE | PCI_COMMAND_BUS_MASTER;
    if new_command != command {
        pci_write_word(bus, device, function, PCI_REG_COMMAND, new_command);
    }
}

/// Read vendor ID and device ID from a PCI device.
fn pci_read_ids(bus: u8, device: u8, function: u8) -> (u16, u16) {
    let value = pci_read_dword(bus, device, function, PCI_REG_VENDOR_ID);
    (value as u16, (value >> 16) as u16)
}

/// Read base class, subclass, and programming interface from a PCI device.
fn pci_read_class(bus: u8, device: u8, function: u8) -> (u8, u8, u8) {
    let base = pci_read_byte(bus, device, function, PCI_REG_BASE_CLASS);
    let sub = pci_read_byte(bus, device, function, PCI_REG_SUBCLASS);
    let prog = pci_read_byte(bus, device, function, PCI_REG_PROG_IF);
    (base, sub, prog)
}

/// Read all 6 BARs from a PCI device.
fn pci_read_bars(bus: u8, device: u8, function: u8) -> [u64; 6] {
    let mut bars: [u64; 6] = [0; 6];
    let mut offset: u16 = PCI_REG_BAR0;
    let mut index: usize = 0;

    while index < 6 {
        let bar = pci_read_dword(bus, device, function, offset);
        bars[index] = bar as u64;

        // Check if this is a 64-bit BAR (bits [1:0] = 01b)
        if (bar & 0x06) == 0x04 && index < 5 {
            let bar_high = pci_read_dword(bus, device, function, offset + 4);
            bars[index] |= (bar_high as u64) << 32;
            index += 1;
            offset += 8;
        } else {
            offset += 4;
        }
        index += 1;
    }
    bars
}

/// Enumerate all PCI functions on bus 0.
pub fn pci_enumerate_bus() {
    for bus in 0u8..=255 {
        for device in 0..32u8 {
            let vendor_id = pci_read_word(bus, device, 0, PCI_REG_VENDOR_ID);
            if vendor_id == 0xFFFF {
                continue;
            }

            let device_id = pci_read_word(bus, device, 0, PCI_REG_DEVICE_ID);
            let (base_class, sub_class, prog_if) =
                pci_read_class(bus, device, 0);
            let header_type = pci_read_byte(bus, device, 0, PCI_REG_HEADER_TYPE);
            let multifunction = header_type & HEADER_TYPE_MULTIFUNC != 0;

            crate::kprintln!(
                "[PCI] bus={} dev={} func=0 vendor={:#06x} device={:#06x} \
                 class={:#04x} subclass={:#04x} prog={:#04x}",
                bus, device, vendor_id, device_id, base_class, sub_class, prog_if
            );

            let bars = pci_read_bars(bus, device, 0);
            for (i, bar) in bars.iter().enumerate() {
                if *bar != 0 && *bar != 0xFFFFFFFF {
                    crate::kprintln!("[PCI]   BAR{} = {:#010x}", i, bar);
                }
            }

            pci_enable_bus_master(bus, device, 0);

            if !multifunction {
                continue;
            }

            for function in 1..8u8 {
                let vendor_id =
                    pci_read_word(bus, device, function, PCI_REG_VENDOR_ID);
                if vendor_id == 0xFFFF {
                    continue;
                }

                let device_id =
                    pci_read_word(bus, device, function, PCI_REG_DEVICE_ID);
                let (base_class, sub_class, prog_if) =
                    pci_read_class(bus, device, function);

                crate::kprintln!(
                    "[PCI] bus={} dev={} func={} vendor={:#06x} device={:#06x} \
                     class={:#04x} subclass={:#04x} prog={:#04x}",
                    bus, device, function, vendor_id, device_id,
                    base_class, sub_class, prog_if
                );

                let bars = pci_read_bars(bus, device, function);
                for (i, bar) in bars.iter().enumerate() {
                    if *bar != 0 && *bar != 0xFFFFFFFF {
                        crate::kprintln!("[PCI]   BAR{} = {:#010x}", i, bar);
                    }
                }

                pci_enable_bus_master(bus, device, function);
            }
        }
    }
}

/// Initialize PCI subsystem: enumerate bus and enable bus mastering.
pub fn pci_init() {
    crate::kprintln!("[PCI] Starting PCI enumeration...");
    pci_enumerate_bus();
    crate::kprintln!("[PCI] Enumeration complete.");
}
