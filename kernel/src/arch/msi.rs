// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! MSI/MSI-X programming on top of the PCI capability list.
//!
//! Discovery lives in [`super::pci`]; this module programs the message
//! address/data of one vector and enables the capability. Vectors are
//! allocated by [`super::vector`] and must have an IDT stub installed.

use super::pci::{self, PciLocation};
use crate::memory::frame::phys_to_virt;

/// MSI/MSI-X programming failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MsiError {
    /// The function has no MSI/MSI-X capability.
    NoCapability,
    /// The MSI-X table does not lie inside the supplied BAR window.
    TableOutOfRange,
}

/// MSI message address for the given local APIC ID (physical destination).
///
/// The APIC ID is 8-bit here; x2APIC IDs above 255 would need the extended
/// destination field.
fn message_address(apic_id: u8) -> u32 {
    0xFEE0_0000 | ((apic_id as u32) << 12)
}

/// Program the first MSI vector and enable MSI.
///
/// MSI uses one message: the address targets the local APIC and the data
/// carries the CPU vector. Multiple-message enable is forced to 0.
pub fn msi_enable(location: PciLocation, apic_id: u8, vector: u8) -> Result<(), MsiError> {
    let capabilities =
        pci::interrupt_capabilities(location.bus, location.device, location.function);
    let msi = capabilities.msi.ok_or(MsiError::NoCapability)?;
    let offset = msi.offset as u16;
    // Disable while programming the message.
    let control = pci::pci_read_word(location.bus, location.device, location.function, offset + 2);
    pci::pci_write_word(
        location.bus,
        location.device,
        location.function,
        offset + 2,
        control & !1,
    );
    pci::pci_write_dword(
        location.bus,
        location.device,
        location.function,
        offset + 4,
        message_address(apic_id),
    );
    if msi.is_64bit {
        pci::pci_write_dword(location.bus, location.device, location.function, offset + 8, 0);
        pci::pci_write_dword(
            location.bus,
            location.device,
            location.function,
            offset + 12,
            vector as u32,
        );
    } else {
        pci::pci_write_dword(
            location.bus,
            location.device,
            location.function,
            offset + 8,
            vector as u32,
        );
    }
    // One message, then enable.
    let control = (pci::pci_read_word(
        location.bus,
        location.device,
        location.function,
        offset + 2,
    ) & !(0x7 << 4))
        | 1;
    pci::pci_write_word(
        location.bus,
        location.device,
        location.function,
        offset + 2,
        control,
    );
    Ok(())
}

/// Disable MSI for the function.
pub fn msi_disable(location: PciLocation) -> Result<(), MsiError> {
    let capabilities =
        pci::interrupt_capabilities(location.bus, location.device, location.function);
    let msi = capabilities.msi.ok_or(MsiError::NoCapability)?;
    let offset = msi.offset as u16;
    let control = pci::pci_read_word(location.bus, location.device, location.function, offset + 2);
    pci::pci_write_word(
        location.bus,
        location.device,
        location.function,
        offset + 2,
        control & !1,
    );
    Ok(())
}

/// Resolve the MSI-X table window: entry pointer, entry count and
/// capability offset.
fn msix_table(
    location: PciLocation,
    table_bar: u8,
    table_base: u64,
    table_len: u64,
) -> Result<(*mut u32, u16, u16), MsiError> {
    let capabilities =
        pci::interrupt_capabilities(location.bus, location.device, location.function);
    let msix = capabilities.msix.ok_or(MsiError::NoCapability)?;
    // The caller-supplied window must be the BAR the capability names.
    if msix.table_bar != table_bar
        || msix.vectors == 0
        || msix.table_offset as u64 + 16 > table_len
    {
        return Err(MsiError::TableOutOfRange);
    }
    let table = table_base
        .checked_add(msix.table_offset as u64)
        .ok_or(MsiError::TableOutOfRange)?;
    Ok((phys_to_virt(table) as *mut u32, msix.vectors, msix.offset as u16))
}

/// Program MSI-X table entry 0 and enable MSI-X.
///
/// `table_bar`/`table_base`/`table_len` describe the BAR window that holds the
/// MSI-X table (the capability's BAR indicator must match). The entry is
/// masked while its address and data are written, then unmasked before the
/// function enable bit is set.
pub fn msix_enable(
    location: PciLocation,
    table_bar: u8,
    table_base: u64,
    table_len: u64,
    apic_id: u8,
    vector: u8,
) -> Result<(), MsiError> {
    let (entry, _, offset) = msix_table(location, table_bar, table_base, table_len)?;
    // SAFETY: the table lies inside the BAR window owned by the caller and is
    // 16-byte aligned by the PCI specification; entries are MMIO.
    unsafe {
        let control = entry.add(3).read_volatile();
        entry.add(3).write_volatile(control | 1);
        entry.add(0).write_volatile(message_address(apic_id));
        entry.add(1).write_volatile(0);
        entry.add(2).write_volatile(vector as u32);
        entry.add(3).write_volatile(control & !1);
    }
    let message = pci::pci_read_word(location.bus, location.device, location.function, offset + 2);
    pci::pci_write_word(
        location.bus,
        location.device,
        location.function,
        offset + 2,
        message | (1 << 15),
    );
    Ok(())
}

/// Mask (`masked = true`) or unmask one MSI-X table entry.
///
/// A masked entry makes the function withhold the message, so the vector is
/// not delivered while it is masked.
pub fn msix_set_entry_mask(
    location: PciLocation,
    table_bar: u8,
    table_base: u64,
    table_len: u64,
    entry_index: u16,
    masked: bool,
) -> Result<(), MsiError> {
    let (entry, entries, _) = msix_table(location, table_bar, table_base, table_len)?;
    if entry_index >= entries {
        return Err(MsiError::TableOutOfRange);
    }
    // SAFETY: the entry index was checked against the table size and the
    // table lies inside the caller's BAR window; vector control is MMIO.
    unsafe {
        let control = entry.add(entry_index as usize * 4 + 3);
        let value = control.read_volatile();
        control.write_volatile(if masked { value | 1 } else { value & !1 });
    }
    Ok(())
}

/// Disable MSI-X for the function (the table entries are left untouched).
pub fn msix_disable(location: PciLocation) -> Result<(), MsiError> {
    let capabilities =
        pci::interrupt_capabilities(location.bus, location.device, location.function);
    let msix = capabilities.msix.ok_or(MsiError::NoCapability)?;
    let offset = msix.offset as u16;
    let message = pci::pci_read_word(location.bus, location.device, location.function, offset + 2);
    pci::pci_write_word(
        location.bus,
        location.device,
        location.function,
        offset + 2,
        message & !(1 << 15),
    );
    Ok(())
}
