// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! AHCI driver adapter for the driver framework.

use super::controller::{self, AhciController};
use super::hba;
use crate::drivers::framework::device::{Device, Match};
use crate::drivers::framework::driver::{Driver, DriverError};
use crate::drivers::framework::irq;
use core::sync::atomic::{AtomicU8, Ordering};
use spin::Mutex;

const AHCI_CLASS: u8 = 0x01;
const AHCI_SUBCLASS: u8 = 0x06;
const AHCI_PROG_IF: u8 = 0x01;
/// The AHCI ABAR is PCI BAR5 (AHCI 1.3.1, section 2.1.2).
const ABAR_BAR: u8 = 5;

pub static AHCI_DRIVER: AhciDriver = AhciDriver;

/// Polled AHCI driver: one controller, one ATA port, one outstanding request.
pub struct AhciDriver;

static INSTANCE: Mutex<Option<AhciController>> = Mutex::new(None);
/// Legacy INTx line claimed by the driver, or `u8::MAX`.
static IRQ_LINE: AtomicU8 = AtomicU8::new(u8::MAX);

impl Driver for AhciDriver {
    fn name(&self) -> &'static str {
        "ahci"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: AHCI_CLASS,
            subclass: AHCI_SUBCLASS,
            prog_if: Some(AHCI_PROG_IF),
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        let (abar, _) = device.mmio_bar(ABAR_BAR).ok_or(DriverError::NoDevice)?;
        if hba::find_ata_port(abar).is_some() {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, device: &Device) -> Result<(), DriverError> {
        match self.try_start(device) {
            Ok(sectors) => {
                crate::kprintln!("AHCI_OK sectors={}", sectors);
                Ok(())
            }
            Err(error) => {
                crate::kprintln!("AHCI_FAIL {}", error.as_str());
                Err(error)
            }
        }
    }

    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().as_ref() {
            controller.quiesce();
        }
        Ok(())
    }

    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().as_mut() {
            controller.resume()?;
        }
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().take() {
            controller.quiesce();
        }
        let line = IRQ_LINE.swap(u8::MAX, Ordering::SeqCst);
        if line != u8::MAX {
            release_irq(line);
        }
        Ok(())
    }

    fn remove(&self, _device: &Device) {
        if let Some(controller) = INSTANCE.lock().take() {
            controller.quiesce();
        }
    }
}

impl AhciDriver {
    fn try_start(&self, device: &Device) -> Result<u64, DriverError> {
        if INSTANCE.lock().is_some() {
            return Err(DriverError::ResourceBusy);
        }
        let (abar, _) = device.mmio_bar(ABAR_BAR).ok_or(DriverError::NoDevice)?;
        let max_addr = device.dma_limit().unwrap_or(u64::MAX);
        let port = hba::find_ata_port(abar).ok_or(DriverError::NoDevice)?;
        controller::record_port(abar, port);
        let line = self.claim_irq(device, abar, port)?;
        match self.start_with(abar, max_addr, line.is_some()) {
            Ok(sectors) => Ok(sectors),
            Err(error) => {
                if let Some(line) = line {
                    release_irq(line);
                }
                Err(error)
            }
        }
    }

    fn start_with(
        &self,
        abar: u64,
        max_addr: u64,
        interrupt_driven: bool,
    ) -> Result<u64, DriverError> {
        let mut controller = AhciController::new(abar, max_addr, interrupt_driven)?;
        if let Err(error) = controller.selftest() {
            // Never leave the port DMA engine running against memory that is
            // about to be freed.
            controller.quiesce();
            return Err(error);
        }
        let sectors = controller.capacity();
        *INSTANCE.lock() = Some(controller);
        Ok(sectors)
    }

    /// Claim the AHCI legacy INTx line when firmware assigned a usable one.
    /// Lines 0 and 1 belong to the timer and keyboard, so only 2..16 are taken.
    fn claim_irq(
        &self,
        device: &Device,
        abar: u64,
        port: u8,
    ) -> Result<Option<u8>, DriverError> {
        let Some(address) = device.id.pci else {
            return Ok(None);
        };
        let line = crate::arch::pci::interrupt_line(address.bus, address.device, address.function);
        if !(2..16).contains(&line) {
            return Ok(None);
        }
        crate::kprintln!(
            "[ahci] legacy INTx line={} pin={}",
            line,
            crate::arch::pci::interrupt_pin(address.bus, address.device, address.function)
        );
        irq::register(line, controller::irq_handler).map_err(|_| DriverError::ResourceBusy)?;
        IRQ_LINE.store(line, Ordering::SeqCst);
        // Drop any stale port interrupt before the line reaches the CPU.
        hba::write_port(abar, port, hba::PORT_IS, 0xFFFF_FFFF);
        crate::arch::interrupts::pic_unmask(line);
        Ok(Some(line))
    }
}

fn release_irq(line: u8) {
    crate::arch::interrupts::pic_mask(line);
    let _ = irq::unregister(line, controller::irq_handler);
    IRQ_LINE.store(u8::MAX, Ordering::SeqCst);
}

/// Get sector count for benchmark testing. Returns None if no AHCI controller is active.
pub fn benchmark_sector_count() -> Option<u64> {
    INSTANCE.lock().as_ref().map(|c| c.capacity())
}

/// Read a sector for benchmark testing. Returns Ok(bytes) or Err(error_string).
pub fn benchmark_read(lba: u64) -> Result<[u8; 512], &'static str> {
    let mut instance = INSTANCE.lock();
    if let Some(ref mut controller) = *instance {
        let mut buf = [0u8; 512];
        controller.read_sector(lba, &mut buf)
            .map(|_| buf)
            .map_err(|_| "read-error")
    } else {
        Err("no-controller")
    }
}

/// Write a sector for benchmark testing. Returns Ok(()) or Err(error_string).
pub fn benchmark_write(lba: u64, sector: &mut [u8; 512]) -> Result<(), &'static str> {
    let mut instance = INSTANCE.lock();
    if let Some(ref mut controller) = *instance {
        controller.write_sector(lba, sector)
            .map(|_| ())
            .map_err(|_| "write-error")
    } else {
        Err("no-controller")
    }
}
