//! Minimal PCI configuration-space access for the UHCI driver.
//!
//! Uses the legacy 0xCF8/0xCFC I/O mechanism (PCI §3.2.2.3.2).

use crate::arch::{inl, outl};

/// Read a byte from PCI config space.
pub(crate) fn pci_read_byte(bus: u8, device: u8, function: u8, offset: u16) -> u8 {
    let value = pci_read_dword(bus, device, function, offset & !0x03);
    let shift = (offset & 0x03) * 8;
    (value >> shift) as u8
}

/// Read a 16-bit value from PCI config space.
pub(crate) fn pci_read_word(bus: u8, device: u8, function: u8, offset: u16) -> u16 {
    let value = pci_read_dword(bus, device, function, offset & !0x02);
    if offset & 0x02 != 0 {
        (value >> 16) as u16
    } else {
        value as u16
    }
}

/// Read a 32-bit value from PCI config space.
pub(crate) fn pci_read_dword(bus: u8, device: u8, function: u8, offset: u16) -> u32 {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(0xCF8, address);
        inl(0xCFC)
    }
}

/// Write a 32-bit value to PCI config space.
fn pci_write_dword(bus: u8, device: u8, function: u8, offset: u16, value: u32) {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(0xCF8, address);
        outl(0xCFC, value);
    }
}

/// Write a 16-bit value to PCI config space.
pub(crate) fn pci_write_word(bus: u8, device: u8, function: u8, offset: u16, value: u16) {
    let current = pci_read_dword(bus, device, function, offset & !0x02);
    let new_value = if offset & 0x02 != 0 {
        (current & 0x0000FFFF) | ((value as u32) << 16)
    } else {
        (current & 0xFFFF0000) | (value as u32)
    };
    pci_write_dword(bus, device, function, offset & !0x02, new_value);
}
