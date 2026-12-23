// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! QEMU `edu` PCI test device driver: the proof for MSI (non-MSI-X).
//!
//! The edu device is a QEMU-only teaching device, not real hardware. It is
//! used here because it is the one emulated PCI function that actually calls
//! `msi_notify` when its interrupt is raised (QEMU's AHCI only raises the
//! legacy INTx line). The driver raises the device interrupt, waits for the
//! MSI in a bounded window and lowers it again; `MSI_OK` is the evidence that
//! the MSI programming and the per-vector LAPIC EOI work end to end.
//!
//! Registers (`hw/misc/edu.c`, BAR0): 0x24 interrupt status, 0x60 raise,
//! 0x64 lower.

use crate::arch::{apic, interrupts, msi};
use crate::drivers::framework::device::{Device, Match, PciAddress};
use crate::drivers::framework::driver::{Driver, DriverError};
use crate::memory::frame::phys_to_virt;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

const EDU_VENDOR: u16 = 0x1234;
const EDU_DEVICE: u16 = 0x11E8;
const REGISTER_BAR: u8 = 0;
const IRQ_STATUS: u64 = 0x24;
const IRQ_RAISE: u64 = 0x60;
const IRQ_LOWER: u64 = 0x64;
/// Bounded wait in `sti; hlt` iterations (~10 ms each).
const WAIT_SPINS: u32 = 100;

pub static EDU_DRIVER: EduDriver = EduDriver;

/// MSI test driver for the QEMU edu device.
pub struct EduDriver;

static INSTANCE: Mutex<Option<Edu>> = Mutex::new(None);
static MSI_FIRED: AtomicBool = AtomicBool::new(false);

/// Registered MSI handler for the edu vector.
pub fn msi_handler() {
    MSI_FIRED.store(true, Ordering::SeqCst);
}

struct Edu {
    mmio: u64,
}

impl Edu {
    fn read(&self, offset: u64) -> u32 {
        // SAFETY: BAR0 is the edu register window granted by the registry.
        unsafe { core::ptr::read_volatile((phys_to_virt(self.mmio) + offset) as *const u32) }
    }

    fn write(&self, offset: u64, value: u32) {
        // SAFETY: as `read`; volatile MMIO write.
        unsafe {
            core::ptr::write_volatile((phys_to_virt(self.mmio) + offset) as *mut u32, value)
        }
    }
}

impl Driver for EduDriver {
    fn name(&self) -> &'static str {
        "edu-msi"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciId {
            vendor: EDU_VENDOR,
            device: EDU_DEVICE,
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
            Ok(()) => {
                crate::kprintln!("MSI_OK");
                Ok(())
            }
            Err(error) => {
                crate::kprintln!("MSI_FAIL {}", error.as_str());
                Err(error)
            }
        }
    }

    fn stop(&self, device: &Device) -> Result<(), DriverError> {
        if let Some(edu) = INSTANCE.lock().take() {
            edu.write(IRQ_LOWER, 1);
            if let Some(address) = device.id.pci {
                let _ = msi::msi_disable(address.location());
            }
        }
        Ok(())
    }
}

impl EduDriver {
    fn try_start(&self, device: &Device) -> Result<(), DriverError> {
        if INSTANCE.lock().is_some() {
            return Err(DriverError::ResourceBusy);
        }
        let (mmio, _) = device.mmio_bar(REGISTER_BAR).ok_or(DriverError::NoDevice)?;
        let address = device.id.pci.ok_or(DriverError::NoDevice)?;
        let vector =
            interrupts::allocate_vector(msi_handler).ok_or(DriverError::ResourceBusy)?;
        let result = self.prove_msi(mmio, address, vector);
        if result.is_err() {
            let _ = msi::msi_disable(address.location());
            interrupts::free_vector(vector);
        }
        result
    }

    fn prove_msi(
        &self,
        mmio: u64,
        address: PciAddress,
        vector: u8,
    ) -> Result<(), DriverError> {
        let apic_id = apic::id() as u8;
        msi::msi_enable(address.location(), apic_id, vector)
            .map_err(|_| DriverError::Internal("msi-enable"))?;
        let edu = Edu { mmio };
        MSI_FIRED.store(false, Ordering::SeqCst);
        edu.write(IRQ_RAISE, 1);
        let mut delivered = false;
        for _ in 0..WAIT_SPINS {
            if MSI_FIRED.swap(false, Ordering::SeqCst) {
                delivered = true;
                break;
            }
            interrupts::idle_once();
        }
        edu.write(IRQ_LOWER, 1);
        if !delivered {
            return Err(DriverError::Timeout);
        }
        if edu.read(IRQ_STATUS) & 1 != 0 {
            return Err(DriverError::Internal("edu-irq-status"));
        }
        *INSTANCE.lock() = Some(edu);
        Ok(())
    }
}

/// Register the edu MSI test driver with the framework registry.
pub fn register() {
    let _ = crate::drivers::framework::registry::register_driver(&EDU_DRIVER);
}
