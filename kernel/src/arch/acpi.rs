// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! ACPI table discovery and MADT (interrupt controller) parsing.
//!
//! The firmware hands over the RSDP address; when it is absent or invalid the
//! legacy BIOS search areas (EBDA and the 0xE0000..0x100000 window) are scanned
//! instead. Only the MADT is consumed: processor list, local APIC address and
//! IO APIC address. Every table read is bounds-checked against the table length
//! declared in its header, and a malformed table yields `None` so the caller
//! can fall back to single-CPU operation instead of panicking.

use super::aml::{self, SleepStates};
use super::MAX_CPUS;
use crate::memory::frame::phys_to_virt;

const DEFAULT_LOCAL_APIC: u64 = 0xFEE0_0000;

/// One enabled processor listed in the MADT.
#[derive(Clone, Copy, Default)]
pub struct ProcessorEntry {
    /// Firmware ACPI processor ID (not the APIC ID).
    pub acpi_id: u8,
    /// Local APIC ID used for SIPI destinations.
    pub apic_id: u8,
}

/// Interrupt-controller topology from the MADT.
pub struct Topology {
    /// Enabled processors, BSP first is not guaranteed; the order is the
    /// firmware's MADT order.
    pub processors: [ProcessorEntry; MAX_CPUS],
    /// Number of valid entries in `processors`.
    pub processor_count: usize,
    /// Base address of the local APIC MMIO page.
    pub local_apic_addr: u64,
    /// Address of the first IO APIC page, or 0 when the MADT lists none.
    pub ioapic_addr: u64,
    /// First global system interrupt number handled by that IO APIC.
    pub ioapic_gsi_base: u32,
}

// --- Raw physical-memory reads -------------------------------------------------

fn read_u8(pa: u64) -> u8 {
    // SAFETY: `pa` lies inside a firmware table validated by the caller.
    unsafe { (phys_to_virt(pa) as *const u8).read_unaligned() }
}

fn read_u16(pa: u64) -> u16 {
    // SAFETY: same contract as `read_u8`; unaligned reads are allowed.
    unsafe { (phys_to_virt(pa) as *const u16).read_unaligned() }
}

fn read_u32(pa: u64) -> u32 {
    // SAFETY: same contract as `read_u8`; unaligned reads are allowed.
    unsafe { (phys_to_virt(pa) as *const u32).read_unaligned() }
}

fn read_u64(pa: u64) -> u64 {
    // SAFETY: same contract as `read_u8`; unaligned reads are allowed.
    unsafe { (phys_to_virt(pa) as *const u64).read_unaligned() }
}

fn signature(pa: u64) -> [u8; 4] {
    [read_u8(pa), read_u8(pa + 1), read_u8(pa + 2), read_u8(pa + 3)]
}

/// ACPI checksum: every byte of the structure summed modulo 256 is zero.
fn checksum_ok(pa: u64, len: usize) -> bool {
    let mut sum = 0u8;
    for offset in 0..len {
        sum = sum.wrapping_add(read_u8(pa + offset as u64));
    }
    sum == 0
}

// --- RSDP discovery ------------------------------------------------------------

/// Validate an RSDP candidate and return its physical address.
fn valid_rsdp(pa: u64) -> Option<u64> {
    const RSDP_SIGNATURE: [u8; 8] = *b"RSD PTR ";
    for (index, expected) in RSDP_SIGNATURE.iter().enumerate() {
        if read_u8(pa + index as u64) != *expected {
            return None;
        }
    }
    if !checksum_ok(pa, 20) {
        return None;
    }
    // Revision 2+ extends the RSDP; a bad extended checksum invalidates it.
    if read_u8(pa + 15) >= 2 && !checksum_ok(pa, 36) {
        return None;
    }
    Some(pa)
}

/// Scan the two legacy BIOS areas for the RSDP (16-byte aligned).
fn scan_legacy_rsdp() -> Option<u64> {
    // The BIOS data area at 0x40E holds the EBDA segment; the first KiB of
    // the EBDA and the 0xE0000..0x100000 ROM window are the standard search
    // areas.
    let ebda = (read_u16(0x40E) as u64) << 4;
    let mut regions = [(ebda, 1024u64), (0xE_0000, 0x2_0000)];
    for (base, len) in &mut regions {
        let start = (*base + 15) & !15;
        let mut pa = start;
        while pa + 20 <= *base + *len {
            if let Some(rsdp) = valid_rsdp(pa) {
                return Some(rsdp);
            }
            pa += 16;
        }
    }
    None
}

// --- SDT search ----------------------------------------------------------------

/// Find a table with `wanted` signature, walking RSDT or XSDT entries.
fn find_table(rsdp: u64, wanted: [u8; 4]) -> Option<u64> {
    let revision = read_u8(rsdp + 15);
    let xsdt = revision >= 2;
    let root = if xsdt {
        read_u64(rsdp + 24)
    } else {
        read_u32(rsdp + 16) as u64
    };
    if root == 0 || root >= 0x1_0000_0000 {
        return None;
    }
    let root_sig = signature(root);
    if root_sig != *b"XSDT" && root_sig != *b"RSDT" {
        return None;
    }
    let entry_size = if root_sig == *b"XSDT" { 8 } else { 4 };
    let length = read_u32(root + 4) as u64;
    if !(36..=0x10_0000).contains(&length) {
        return None;
    }
    let count = (length - 36) / entry_size;
    for index in 0..count {
        let entry = root + 36 + index * entry_size;
        let pa = if entry_size == 8 {
            read_u64(entry)
        } else {
            read_u32(entry) as u64
        };
        if pa == 0 || pa >= 0x1_0000_0000 {
            continue;
        }
        if signature(pa) != wanted {
            continue;
        }
        let table_len = read_u32(pa + 4) as usize;
        if table_len >= 36 && checksum_ok(pa, table_len) {
            return Some(pa);
        }
    }
    None
}

// --- MADT ---------------------------------------------------------------------

fn parse_madt(madt: u64) -> Option<Topology> {
    let length = read_u32(madt + 4) as u64;
    if length < 44 {
        return None;
    }
    let mut topology = Topology {
        processors: [ProcessorEntry::default(); MAX_CPUS],
        processor_count: 0,
        local_apic_addr: read_u32(madt + 36) as u64,
        ioapic_addr: 0,
        ioapic_gsi_base: 0,
    };

    let mut offset = 44u64;
    while offset + 2 <= length {
        let record_type = read_u8(madt + offset);
        let record_len = read_u8(madt + offset + 1) as u64;
        if record_len < 2 || offset + record_len > length {
            // A truncated or zero-length record means the table cannot be
            // trusted; drop the whole topology rather than half of it.
            return None;
        }
        match record_type {
            // Processor Local APIC: enabled processors only.
            0 if record_len >= 8 => {
                let flags = read_u32(madt + offset + 4);
                if flags & 1 != 0 && topology.processor_count < MAX_CPUS {
                    let entry = &mut topology.processors[topology.processor_count];
                    entry.acpi_id = read_u8(madt + offset + 2);
                    entry.apic_id = read_u8(madt + offset + 3);
                    topology.processor_count += 1;
                }
            }
            // IO APIC: keep the first one (QEMU PC exposes exactly one).
            1 if record_len >= 12 => {
                if topology.ioapic_addr == 0 {
                    topology.ioapic_addr = read_u32(madt + offset + 4) as u64;
                    topology.ioapic_gsi_base = read_u32(madt + offset + 8);
                }
            }
            // Local APIC Address Override.
            5 if record_len >= 12 => {
                topology.local_apic_addr = read_u64(madt + offset + 4);
            }
            // x2APIC entries: accepted while the ID fits the xAPIC field.
            9 if record_len >= 16 => {
                let apic_id = read_u32(madt + offset + 4);
                let flags = read_u32(madt + offset + 8);
                if flags & 1 != 0
                    && apic_id <= u8::MAX as u32
                    && topology.processor_count < MAX_CPUS
                {
                    let entry = &mut topology.processors[topology.processor_count];
                    entry.acpi_id = read_u32(madt + offset + 12) as u8;
                    entry.apic_id = apic_id as u8;
                    topology.processor_count += 1;
                }
            }
            _ => {}
        }
        offset += record_len;
    }

    if topology.processor_count == 0 {
        return None;
    }
    if topology.local_apic_addr == 0 {
        topology.local_apic_addr = DEFAULT_LOCAL_APIC;
    }
    Some(topology)
}

/// Discover the interrupt-controller topology from ACPI tables.
///
/// `rsdp_hint` is the firmware-provided RSDP address. When it is absent or
/// does not validate, the legacy search areas are scanned. Returns `None`
/// when no valid MADT exists, in which case the caller must stay on the
/// single-CPU PIC fallback.
pub fn discover(rsdp_hint: Option<u64>) -> Option<Topology> {
    let rsdp = find_rsdp(rsdp_hint)?;
    let madt = find_table(rsdp, *b"APIC")?;
    parse_madt(madt)
}

// --- FADT / power management ---------------------------------------------------

/// Subset of the ACPI Generic Address Structure used by power registers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GenericAddress {
    /// Address space: 0 = memory, 1 = I/O, 2 = PCI configuration.
    pub space: u8,
    /// Register access size: 1 = byte, 2 = word, 3 = dword (0 = undefined).
    pub access_size: u8,
    /// Physical address or I/O port of the register.
    pub address: u64,
}

/// Power-management facts from the FADT.
#[derive(Clone, Copy)]
pub struct PowerTables {
    /// PM1a control register (sleep type + sleep enable live here).
    pub pm1a_cnt: u16,
    /// PM1b control register, or 0 when the platform has none.
    pub pm1b_cnt: u16,
    /// Reset register advertised by the FADT, when the RESET_REG flag is set.
    pub reset_reg: Option<GenericAddress>,
    /// Value written to the reset register.
    pub reset_value: u8,
    /// SCI interrupt line.
    pub sci_irq: u16,
    /// SLP_TYP values from the DSDT `\_S1_`..`\_S5_` packages (index 0..4).
    pub sleep: SleepStates,
}

/// Locate the RSDP: the firmware hint first, then the legacy BIOS areas.
fn find_rsdp(rsdp_hint: Option<u64>) -> Option<u64> {
    rsdp_hint.and_then(valid_rsdp).or_else(scan_legacy_rsdp)
}

/// Discover FADT power-management fields (sleep control blocks and reset
/// register). Sleep-state *types* (`\_S1_`..`\_S5_`) come from the DSDT AML and
/// are not evaluated yet.
pub fn discover_power(rsdp_hint: Option<u64>) -> Option<PowerTables> {
    let rsdp = find_rsdp(rsdp_hint)?;
    let fadt = find_table(rsdp, *b"FACP")?;
    let mut tables = parse_fadt(fadt)?;
    tables.sleep = match dsdt_range(rsdp) {
        Some((base, length)) => aml::scan_sleep_states(base, length),
        None => [None; 5],
    };
    Some(tables)
}

/// Payload range of the DSDT referenced by the FADT (header excluded).
fn dsdt_range(rsdp: u64) -> Option<(u64, usize)> {
    let fadt = find_table(rsdp, *b"FACP")?;
    let length = read_u32(fadt + 4) as u64;
    // Prefer the 64-bit X_DSDT field when the FADT is long enough.
    let mut dsdt = read_u32(fadt + 40) as u64;
    if length >= 148 {
        let extended = read_u64(fadt + 140);
        if extended != 0 {
            dsdt = extended;
        }
    }
    if dsdt == 0 || signature(dsdt) != *b"DSDT" {
        return None;
    }
    let table_len = read_u32(dsdt + 4) as usize;
    if table_len < 36 {
        return None;
    }
    Some((dsdt + 36, table_len - 36))
}

fn parse_fadt(fadt: u64) -> Option<PowerTables> {
    // The legacy PM1 block fields end at FLAGS (offset 112..116). RESET_REG
    // (116..129) only exists in FADT revisions long enough to contain it.
    let length = read_u32(fadt + 4) as u64;
    if length < 116 {
        return None;
    }
    let flags = read_u32(fadt + 112);
    let pm1a_cnt = read_u32(fadt + 64) as u16;
    if pm1a_cnt == 0 {
        return None;
    }
    let reset_reg = if length >= 129 && flags & (1 << 10) != 0 {
        Some(GenericAddress {
            space: read_u8(fadt + 116),
            access_size: read_u8(fadt + 119),
            address: read_u64(fadt + 120),
        })
    } else {
        None
    };
    Some(PowerTables {
        pm1a_cnt,
        pm1b_cnt: read_u32(fadt + 68) as u16,
        reset_reg,
        reset_value: if length >= 129 { read_u8(fadt + 128) } else { 0 },
        sci_irq: read_u16(fadt + 46),
        sleep: [None; 5],
    })
}

/// This CPU's local APIC ID from CPUID.1:EBX[31:24].
pub fn bsp_apic_id() -> u8 {
    (super::cpuid(1, 0).1 >> 24) as u8
}
