// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! AHCI HBA register access and port bring-up.
//!
//! Register layout from the AHCI 1.3.1 specification: generic host control at
//! ABAR offset 0, one port register block every 0x80 bytes starting at 0x100.

use crate::drivers::framework::driver::DriverError;
use crate::memory::frame::phys_to_virt;

pub const HBA_CAP: u64 = 0x00;
pub const HBA_GHC: u64 = 0x04;
pub const HBA_PI: u64 = 0x0C;

const PORT_BASE: u64 = 0x100;
const PORT_STRIDE: u64 = 0x80;

const PORT_CLB: u64 = 0x00;
const PORT_CLBU: u64 = 0x04;
const PORT_FB: u64 = 0x08;
const PORT_FBU: u64 = 0x0C;
pub const PORT_IS: u64 = 0x10;
pub const PORT_IE: u64 = 0x14;
pub const PORT_CMD: u64 = 0x18;
pub const PORT_TFD: u64 = 0x20;
const PORT_SIG: u64 = 0x24;
const PORT_SSTS: u64 = 0x28;
const PORT_SERR: u64 = 0x30;
pub const PORT_CI: u64 = 0x38;

const GHC_AE: u32 = 1 << 31;
/// Global interrupt enable (GHC.IE).
const GHC_IE: u32 = 1 << 1;
const CMD_ST: u32 = 1 << 0;
const CMD_SUD: u32 = 1 << 1;
const CMD_POD: u32 = 1 << 2;
const CMD_FRE: u32 = 1 << 4;
/// Interface communication control: active power state (bits 31:28).
const CMD_ICC_ACTIVE: u32 = 1 << 28;
/// FIS receive running (read-only).
const CMD_FR: u32 = 1 << 14;
/// Command list running (read-only).
const CMD_CR: u32 = 1 << 15;

/// Task file error / device fault.
pub const TFD_ERR: u32 = 1 << 0;
pub const TFD_DF: u32 = 1 << 5;

const SSTS_DET_MASK: u32 = 0xF;
const SSTS_DET_READY: u32 = 3;
pub const SIG_ATA: u32 = 0x0000_0101;/// CAP.S64A: 64-bit addressing supported.
const CAP_S64A: u32 = 1 << 31;

/// Task file error (PxIS bit 30).
pub const IS_TFES: u32 = 1 << 30;

fn port_base(port: u8) -> u64 {
    PORT_BASE + port as u64 * PORT_STRIDE
}

/// Read an HBA register.
pub fn read(abar: u64, offset: u64) -> u32 {
    // SAFETY: `abar` is the MMIO window granted to this driver by the registry
    // and `offset` stays inside the HBA register space.
    unsafe { core::ptr::read_volatile((phys_to_virt(abar) + offset) as *const u32) }
}

/// Write an HBA register.
pub fn write(abar: u64, offset: u64, value: u32) {
    // SAFETY: as `read`; volatile MMIO write of a reserved register range.
    unsafe { core::ptr::write_volatile((phys_to_virt(abar) + offset) as *mut u32, value) }
}

/// Read a register of port `port`.
pub fn read_port(abar: u64, port: u8, offset: u64) -> u32 {
    read(abar, port_base(port) + offset)
}

/// Write a register of port `port`.
pub fn write_port(abar: u64, port: u8, offset: u64, value: u32) {
    write(abar, port_base(port) + offset, value)
}

/// Whether the controller can use 64-bit DMA addresses (CAP.S64A).
pub fn supports_64bit(abar: u64) -> bool {
    read(abar, HBA_CAP) & CAP_S64A != 0
}

/// Find the first implemented port with an attached ATA disk.
pub fn find_ata_port(abar: u64) -> Option<u8> {
    let cap = read(abar, HBA_CAP);
    // CAP.NP (bits 4:0) is the number of ports minus one.
    let ports = ((cap & 0x1F) + 1) as u8;
    let implemented = read(abar, HBA_PI);
    for port in 0..ports.min(32) {
        if implemented & (1 << port) == 0 {
            continue;
        }
        let base = port_base(port);
        let ssts = read(abar, base + PORT_SSTS);
        let signature = read(abar, base + PORT_SIG);
        // 0xFFFF_FFFF means the FIS receive engine never ran, so the
        // signature is not populated yet; the caller re-checks it after
        // starting the engine.
        if ssts & SSTS_DET_MASK == SSTS_DET_READY
            && (signature == SIG_ATA || signature == 0xFFFF_FFFF)
        {
            return Some(port);
        }
    }
    None
}

/// Current device signature of `port` (0x101 for an ATA disk).
pub fn port_signature(abar: u64, port: u8) -> u32 {
    read(abar, port_base(port) + PORT_SIG)
}

/// Bring one port's engines up on the given command list and FIS memory.
pub fn start_port(abar: u64, port: u8, command_list: u64, fis: u64) -> Result<(), DriverError> {
    let base = port_base(port);
    let ghc = read(abar, HBA_GHC);
    if ghc & (GHC_AE | GHC_IE) != GHC_AE | GHC_IE {
        write(abar, HBA_GHC, ghc | GHC_AE | GHC_IE);
    }

    // Power on the device, allow spin-up and request the active state.
    let cmd = read(abar, base + PORT_CMD);
    write(abar, base + PORT_CMD, cmd | CMD_POD | CMD_SUD | CMD_ICC_ACTIVE);

    // Stop the engines before reprogramming the ring addresses.
    let cmd = read(abar, base + PORT_CMD);
    write(abar, base + PORT_CMD, cmd & !(CMD_ST | CMD_FRE));
    for _ in 0..1_000_000 {
        if read(abar, base + PORT_CMD) & (CMD_CR | CMD_FR) == 0 {
            break;
        }
    }
    if read(abar, base + PORT_CMD) & (CMD_CR | CMD_FR) != 0 {
        crate::kprintln!(
            "[ahci] engine stop timed out: PxCMD={:#010x}",
            read(abar, base + PORT_CMD)
        );
        return Err(DriverError::Internal("ahci-engine-stop"));
    }

    write(abar, base + PORT_CLB, command_list as u32);
    write(abar, base + PORT_CLBU, (command_list >> 32) as u32);
    write(abar, base + PORT_FB, fis as u32);
    write(abar, base + PORT_FBU, (fis >> 32) as u32);

    // Clear pending error bits before enabling the engines.
    write(abar, base + PORT_SERR, 0xFFFF_FFFF);
    write(abar, base + PORT_IS, 0xFFFF_FFFF);
    // Deliver D2H FIS (completion) and task-file-error interrupts to the
    // registered driver handler.
    write(abar, base + PORT_IE, IS_TFES | 1);

    let cmd = read(abar, base + PORT_CMD);
    write(abar, base + PORT_CMD, cmd | CMD_FRE);
    let cmd = read(abar, base + PORT_CMD);
    write(abar, base + PORT_CMD, cmd | CMD_ST);
    Ok(())
}

/// Stop the port engines, leaving ring memory programmed but inactive.
pub fn stop_port(abar: u64, port: u8) {
    let base = port_base(port);
    let cmd = read(abar, base + PORT_CMD);
    write(abar, base + PORT_CMD, cmd & !(CMD_ST | CMD_FRE));
}
