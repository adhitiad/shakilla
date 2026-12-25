// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! NVMe driver adapter for the driver framework.

use super::controller::{msi_handler, NvmeController};
use crate::drivers::framework::device::{Device, Match, PciAddress};
use crate::drivers::framework::driver::{Driver, DriverError};
use spin::Mutex;

const NVME_CLASS: u8 = 0x01;
const NVME_SUBCLASS: u8 = 0x08;
const NVME_PROG_IF: u8 = 0x02;
/// NVMe controller registers are BAR0 (NVMe 1.4, section 3.1.1).
const REGISTER_BAR: u8 = 0;

pub static NVME_DRIVER: NvmeDriver = NvmeDriver;

/// NVMe driver: one controller, one namespace, one I/O queue pair. The I/O
/// queue signals MSI-X; the driver still polls the completion entry, and the
/// interrupt is verified once at boot.
pub struct NvmeDriver;

static INSTANCE: Mutex<Option<NvmeController>> = Mutex::new(None);

impl Driver for NvmeDriver {
    fn name(&self) -> &'static str {
        "nvme"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: NVME_CLASS,
            subclass: NVME_SUBCLASS,
            prog_if: Some(NVME_PROG_IF),
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.mmio_bar(REGISTER_BAR).is_some() {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, device: &Device) -> Result<(), DriverError> {
        match self.try_start(device) {
            Ok(sectors) => {
                crate::kprintln!("NVME_OK sectors={}", sectors);
                Ok(())
            }
            Err(error) => {
                crate::kprintln!("NVME_FAIL {}", error.as_str());
                Err(error)
            }
        }
    }

    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().as_ref() {
            controller.quiesce()?;
        }
        Ok(())
    }

    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().as_mut() {
            controller.resume()?;
        }
        Ok(())
    }

    fn stop(&self, device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().take() {
            // Quiesce, release the MSI-X vector and disable the capability even
            // when the controller does not acknowledge the disable.
            let result = controller.quiesce();
            if let Some(address) = device.id.pci {
                let _ = crate::arch::msi::msix_disable(address.location());
            }
            crate::arch::interrupts::free_vector(controller.io_vector());
            return result;
        }
        Ok(())
    }

    fn remove(&self, _device: &Device) {
        if let Some(controller) = INSTANCE.lock().take() {
            let _ = controller.quiesce();
            crate::arch::interrupts::free_vector(controller.io_vector());
        }
    }
}

impl NvmeDriver {
    fn try_start(&self, device: &Device) -> Result<u64, DriverError> {
        if INSTANCE.lock().is_some() {
            return Err(DriverError::ResourceBusy);
        }
        let (bar0, bar0_len) = device.mmio_bar(REGISTER_BAR).ok_or(DriverError::NoDevice)?;
        let address = device.id.pci.ok_or(DriverError::NoDevice)?;
        let max_addr = device.dma_limit().unwrap_or(u64::MAX);
        let vector = crate::arch::interrupts::allocate_vector(msi_handler)
            .ok_or(DriverError::ResourceBusy)?;
        match self.start_with_vector(bar0, bar0_len, max_addr, address, vector) {
            Ok(sectors) => Ok(sectors),
            Err(error) => {
                crate::arch::interrupts::free_vector(vector);
                Err(error)
            }
        }
    }

    fn start_with_vector(
        &self,
        bar0: u64,
        bar0_len: u64,
        max_addr: u64,
        address: PciAddress,
        vector: u8,
    ) -> Result<u64, DriverError> {
        // The controller rejects a nonzero completion-queue vector while
        // MSI-X is disabled, so the table entry is programmed first.
        let apic_id = crate::arch::apic::id() as u8;
        crate::arch::msi::msix_enable(
            address.location(),
            REGISTER_BAR,
            bar0,
            bar0_len,
            apic_id,
            vector,
        )
        .map_err(|_| DriverError::Internal("msix-enable"))?;
        let mut controller = match NvmeController::new(bar0, max_addr, vector) {
            Ok(controller) => controller,
            Err(error) => {
                let _ = crate::arch::msi::msix_disable(address.location());
                return Err(error);
            }
        };
        if let Err(error) = controller.selftest() {
            let _ = controller.quiesce();
            let _ = crate::arch::msi::msix_disable(address.location());
            return Err(error);
        }
        if let Err(error) = controller.verify_msi() {
            let _ = controller.quiesce();
            let _ = crate::arch::msi::msix_disable(address.location());
            return Err(error);
        }
        if let Err(error) = controller.verify_interrupt_driven() {
            let _ = controller.quiesce();
            let _ = crate::arch::msi::msix_disable(address.location());
            return Err(error);
        }
        if let Err(error) = self.verify_masking(&mut controller, address.location(), bar0, bar0_len) {
            let _ = controller.quiesce();
            let _ = crate::arch::msi::msix_disable(address.location());
            return Err(error);
        }
        let sectors = controller.capacity();
        *INSTANCE.lock() = Some(controller);
        Ok(sectors)
    }

    /// Prove per-vector masking: with table entry 0 masked, a polled command
    /// completes but must not deliver an interrupt; unmasking restores it.
    fn verify_masking(
        &self,
        controller: &mut NvmeController,
        location: crate::arch::pci::PciLocation,
        bar0: u64,
        bar0_len: u64,
    ) -> Result<(), DriverError> {
        crate::arch::msi::msix_set_entry_mask(location, REGISTER_BAR, bar0, bar0_len, 0, true)
            .map_err(|_| DriverError::Internal("msix-mask"))?;
        let mut data = [0u8; 512];
        controller.polled_read_sector(0, &mut data)?;
        // Two idle windows give a wrongly delivered interrupt a chance to
        // arrive before the masked period is declared clean.
        crate::arch::interrupts::idle_once();
        crate::arch::interrupts::idle_once();
        if NvmeController::take_msi_notification() {
            return Err(DriverError::Internal("msix-mask-ignored"));
        }
        crate::arch::msi::msix_set_entry_mask(location, REGISTER_BAR, bar0, bar0_len, 0, false)
            .map_err(|_| DriverError::Internal("msix-unmask"))
    }
}

const SECTOR_SIZE: usize = 512;

/// Get sector count for benchmark testing. Returns None if no NVMe controller is active.
pub fn benchmark_sector_count() -> Option<u64> {
    INSTANCE.lock().as_ref().map(|c| c.capacity())
}

/// Read a sector for benchmark testing. Returns Ok(bytes) or Err(error_string).
pub fn benchmark_read(lba: u64) -> Result<[u8; SECTOR_SIZE], &'static str> {
    let mut instance = INSTANCE.lock();
    if let Some(ref mut controller) = *instance {
        let mut buf = [0u8; SECTOR_SIZE];
        controller.polled_read_sector(lba, &mut buf)
            .map(|_| buf)
            .map_err(|_| "read-error")
    } else {
        Err("no-controller")
    }
}

/// Write a sector for benchmark testing. Returns Ok(()) or Err(error_string).
pub fn benchmark_write(lba: u64, sector: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
    let mut instance = INSTANCE.lock();
    if let Some(ref mut controller) = *instance {
        controller.write_sector(lba, sector)
            .map(|_| ())
            .map_err(|_| "write-error")
    } else {
        Err("no-controller")
    }
}
