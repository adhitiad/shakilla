// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! AHCI controller: command list, register FIS, PRDT and sector transfers.
//!
//! One command slot is used and one request is outstanding at a time. The
//! command list (1 KiB), FIS receive area (256 B), command table (one page:
//! 64-byte command FIS, 64 bytes reserved, PRDT at offset 128) and the data
//! buffer are separate DMA allocations owned by the controller.

use super::hba;
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

/// Port registers recorded for the IRQ handler; written before the legacy
/// line is unmasked.
static IRQ_ABAR: AtomicU64 = AtomicU64::new(0);
static IRQ_PORT: AtomicU8 = AtomicU8::new(0);
static COMMAND_DONE: AtomicBool = AtomicBool::new(false);
/// Bounded interrupt wait in `sti; hlt` iterations (~10 ms each).
const IRQ_WAIT_SPINS: u32 = 100;

/// Legacy INTx handler: clears the port interrupt status and records the
/// completion. Runs in IRQ context and never takes a lock.
pub fn irq_handler() -> bool {
    let abar = IRQ_ABAR.load(Ordering::SeqCst);
    if abar == 0 {
        return false;
    }
    let port = IRQ_PORT.load(Ordering::SeqCst);
    let status = hba::read_port(abar, port, hba::PORT_IS);
    if status == 0 {
        // Shared line: the interrupt belongs to another device.
        return false;
    }
    hba::write_port(abar, port, hba::PORT_IS, status);
    COMMAND_DONE.store(true, Ordering::SeqCst);
    true
}

/// Record the port the IRQ handler must inspect. Must run before the legacy
/// line is unmasked so a stale device interrupt cannot storm.
pub fn record_port(abar: u64, port: u8) {
    IRQ_ABAR.store(abar, Ordering::SeqCst);
    IRQ_PORT.store(port, Ordering::SeqCst);
}
use core::sync::atomic::fence;

const SECTOR_SIZE: usize = 512;
const COMMAND_LIST_BYTES: usize = 32 * 32;
const FIS_BYTES: usize = 256;
const COMMAND_TABLE_BYTES: usize = 4096;
const PRDT_OFFSET: usize = 128;
const WAIT_SPINS: u32 = 20_000_000;

const FIS_TYPE_REG_H2D: u8 = 0x27;
/// FIS byte 1: C bit marks a command (as opposed to a device control).
const FIS_COMMAND: u8 = 1 << 7;
const ATA_IDENTIFY: u8 = 0xEC;
const ATA_READ_DMA_EXT: u8 = 0x25;
const ATA_WRITE_DMA_EXT: u8 = 0x35;

/// One AHCI port with its rings and one-sector data buffer.
pub struct AhciController {
    abar: u64,
    port: u8,
    command_list: DmaBuffer,
    /// FIS receive area written by the HBA through PxFB; read only for
    /// diagnostics of a failed task file.
    fis: DmaBuffer,
    command_table: DmaBuffer,
    data: DmaBuffer,
    capacity: u64,
    /// Wait for the legacy interrupt instead of polling PxCI.
    interrupt_driven: bool,
}

impl AhciController {
    /// Initialize the first ATA port of the HBA and identify the disk.
    pub fn new(
        abar: u64,
        max_addr: u64,
        interrupt_driven: bool,
    ) -> Result<Self, DriverError> {
        let port = hba::find_ata_port(abar).ok_or(DriverError::NoDevice)?;
        record_port(abar, port);
        // Without CAP.S64A only 32-bit physical addresses are legal.
        let limit = if hba::supports_64bit(abar) {
            max_addr
        } else {
            max_addr.min(0x1_0000_0000)
        };
        let command_list =
            DmaBuffer::new(COMMAND_LIST_BYTES, limit).map_err(|_| DriverError::DmaFailure)?;
        let fis = DmaBuffer::new(FIS_BYTES, limit).map_err(|_| DriverError::DmaFailure)?;
        let command_table =
            DmaBuffer::new(COMMAND_TABLE_BYTES, limit).map_err(|_| DriverError::DmaFailure)?;
        let data = DmaBuffer::new(4096, limit).map_err(|_| DriverError::DmaFailure)?;
        hba::start_port(abar, port, command_list.phys_addr(), fis.phys_addr())?;
        if hba::port_signature(abar, port) != hba::SIG_ATA {
            hba::stop_port(abar, port);
            return Err(DriverError::NoDevice);
        }
        let mut controller = Self {
            abar,
            port,
            command_list,
            fis,
            command_table,
            data,
            capacity: 0,
            interrupt_driven,
        };
        if let Err(error) = controller.identify() {
            hba::stop_port(abar, port);
            return Err(error);
        }
        Ok(controller)
    }

    /// Number of 512-byte sectors reported by IDENTIFY DEVICE.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    fn identify(&mut self) -> Result<(), DriverError> {
        self.issue(ATA_IDENTIFY, 0, 0, false, SECTOR_SIZE as u32)?;
        let data = self.data.as_slice();
        let word = |index: usize| -> u16 {
            (data[index * 2] as u16) | ((data[index * 2 + 1] as u16) << 8)
        };
        let sectors = if word(83) & (1 << 10) != 0 {
            (word(100) as u64)
                | ((word(101) as u64) << 16)
                | ((word(102) as u64) << 32)
                | ((word(103) as u64) << 48)
        } else {
            (word(60) as u64) | ((word(61) as u64) << 16)
        };
        if sectors == 0 {
            return Err(DriverError::NoDevice);
        }
        self.capacity = sectors;
        Ok(())
    }

    /// Read one sector through a DMA request.
    pub fn read_sector(
        &mut self,
        lba: u64,
        buffer: &mut [u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        if lba >= self.capacity {
            return Err(DriverError::Internal("ahci-range"));
        }
        self.issue(ATA_READ_DMA_EXT, lba, 1, false, SECTOR_SIZE as u32)?;
        buffer.copy_from_slice(&self.data.as_slice()[..SECTOR_SIZE]);
        Ok(())
    }

    /// Write one sector through a DMA request.
    pub fn write_sector(
        &mut self,
        lba: u64,
        buffer: &[u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        if lba >= self.capacity {
            return Err(DriverError::Internal("ahci-range"));
        }
        self.data.as_mut_slice()[..SECTOR_SIZE].copy_from_slice(buffer);
        self.issue(ATA_WRITE_DMA_EXT, lba, 1, true, SECTOR_SIZE as u32)
    }

    /// Prove the data path: write a pattern to the last sector, read it back
    /// and check the range guard.
    pub fn selftest(&mut self) -> Result<(), DriverError> {
        if self.capacity == 0 {
            return Err(DriverError::NoDevice);
        }
        let sector = self.capacity - 1;
        let mut pattern = [0u8; SECTOR_SIZE];
        for (index, byte) in pattern.iter_mut().enumerate() {
            *byte = (index as u8) ^ 0x5A;
        }
        self.write_sector(sector, &pattern)?;
        let mut readback = [0u8; SECTOR_SIZE];
        self.read_sector(sector, &mut readback)?;
        if readback != pattern {
            return Err(DriverError::Internal("ahci-readback"));
        }
        let mut data = [0u8; SECTOR_SIZE];
        if self.read_sector(self.capacity, &mut data)
            != Err(DriverError::Internal("ahci-range"))
        {
            return Err(DriverError::Internal("ahci-range-check"));
        }
        Ok(())
    }

    /// Stop the port engines before sleep or removal.
    pub fn quiesce(&self) {
        hba::stop_port(self.abar, self.port);
    }

    /// Restart the engines on the existing rings and re-identify.
    pub fn resume(&mut self) -> Result<(), DriverError> {
        hba::start_port(
            self.abar,
            self.port,
            self.command_list.phys_addr(),
            self.fis.phys_addr(),
        )?;
        // Retry identify once: after port start the device may need a moment
        // before it accepts commands.
        self.identify().or_else(|_| {
            crate::arch::hlt();
            self.identify()
        })
    }

    /// Build slot 0 for one command and poll it to completion.
    fn issue(
        &mut self,
        command: u8,
        lba: u64,
        count: u16,
        write: bool,
        bytes: u32,
    ) -> Result<(), DriverError> {
        if bytes == 0 || bytes as usize > self.data.len() {
            return Err(DriverError::Internal("ahci-transfer"));
        }
        let table_phys = self.command_table.phys_addr();
        let data_phys = self.data.phys_addr();

        // Command header, slot 0 (AHCI 1.3.1): DW0 = CFL(4:0) | W(6) |
        // PRDTL(31:16), DW1 = PRDBC, DW2 = CTBA, DW3 = CTBAU, DW4..7 reserved.
        {
            let header = self.command_list.as_mut_slice().as_mut_ptr();
            // SAFETY: slot 0 lies inside the DMA region owned by this
            // controller; unaligned u32 writes are allowed.
            unsafe {
                (header as *mut u32).write_unaligned(
                    5 | if write { 1 << 6 } else { 0 } | (1 << 16),
                );
                (header.add(4) as *mut u32).write_unaligned(0);
                (header.add(8) as *mut u32).write_unaligned(table_phys as u32);
                (header.add(12) as *mut u32).write_unaligned((table_phys >> 32) as u32);
                for offset in (16..32).step_by(4) {
                    (header.add(offset) as *mut u32).write_unaligned(0);
                }
            }
        }

        // Register H2D FIS and one PRDT entry.
        {
            let table = self.command_table.as_mut_slice().as_mut_ptr();
            // SAFETY: the command table page is owned by this controller and
            // the PRDT entry at offset 128 stays inside it.
            unsafe {
                for offset in 0..64 {
                    table.add(offset).write_volatile(0);
                }
                table.write_volatile(FIS_TYPE_REG_H2D);
                table.add(1).write_volatile(FIS_COMMAND);
                table.add(2).write_volatile(command);
                table.add(3).write_volatile(0);
                table.add(4).write_volatile(lba as u8);
                table.add(5).write_volatile((lba >> 8) as u8);
                table.add(6).write_volatile((lba >> 16) as u8);
                // Device register: LBA bit for LBA48 commands, zero for
                // IDENTIFY (the drive ignores it).
                table
                    .add(7)
                    .write_volatile(if command == ATA_IDENTIFY { 0 } else { 0x40 });
                table.add(8).write_volatile((lba >> 24) as u8);
                table.add(9).write_volatile((lba >> 32) as u8);
                table.add(10).write_volatile((lba >> 40) as u8);
                table.add(11).write_volatile(0);
                table.add(12).write_volatile(count as u8);
                table.add(13).write_volatile((count >> 8) as u8);
                table.add(14).write_volatile(0);
                table.add(15).write_volatile(0);
                let prdt = table.add(PRDT_OFFSET);
                (prdt as *mut u32).write_unaligned(data_phys as u32);
                (prdt.add(4) as *mut u32).write_unaligned((data_phys >> 32) as u32);
                (prdt.add(8) as *mut u32).write_unaligned(0);
                (prdt.add(12) as *mut u32).write_unaligned(bytes - 1);
            }
        }

        hba::write_port(self.abar, self.port, hba::PORT_IS, 0xFFFF_FFFF);
        // Order the command structures before the doorbell write; the port
        // I/O asm does not act as a compiler barrier on its own.
        fence(Ordering::SeqCst);
        COMMAND_DONE.store(false, Ordering::SeqCst);
        hba::write_port(self.abar, self.port, hba::PORT_CI, 1);
        let mut completed = false;
        if self.interrupt_driven {
            for _ in 0..IRQ_WAIT_SPINS {
                if COMMAND_DONE.swap(false, Ordering::SeqCst) {
                    completed = true;
                    break;
                }
                crate::arch::interrupts::idle_once();
            }
            hba::write_port(self.abar, self.port, hba::PORT_IS, 0xFFFF_FFFF);
        } else {
            for _ in 0..WAIT_SPINS {
                if hba::read_port(self.abar, self.port, hba::PORT_CI) & 1 == 0 {
                    completed = true;
                    break;
                }
                core::hint::spin_loop();
            }
        }
        if !completed {
            crate::kprintln!(
                "[ahci] command {:#04x} timed out: PxCMD={:#010x} PxCI={:#010x} PxTFD={:#010x}",
                command,
                hba::read_port(self.abar, self.port, hba::PORT_CMD),
                hba::read_port(self.abar, self.port, hba::PORT_CI),
                hba::read_port(self.abar, self.port, hba::PORT_TFD)
            );
            return Err(DriverError::Internal("ahci-cmd-timeout"));
        }
        let task_file = hba::read_port(self.abar, self.port, hba::PORT_TFD);
        if task_file & (hba::TFD_ERR | hba::TFD_DF) != 0 {
            self.log_taskfile();
            return Err(DriverError::BusError);
        }
        Ok(())
    }

    /// Dump the device-to-host register FIS after a failed command.
    fn log_taskfile(&self) {
        let fis = self.fis.as_slice();
        crate::kprintln!(
            "[ahci] task file error: status={:#04x} error={:#04x}",
            fis[2],
            fis[3]
        );
    }
}
