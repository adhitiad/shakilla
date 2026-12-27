// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Small transport facade over legacy virtio PCI and virtio-mmio v2.

use super::mmio::{VirtioMmio, VirtioMmioError};
use super::pci::{VirtioError, VirtioPci};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransportError {
    ResetTimeout,
    FeatureMissing,
    BadMagic,
    BadVersion,
}

impl From<VirtioError> for TransportError {
    fn from(value: VirtioError) -> Self {
        match value {
            VirtioError::ResetTimeout => Self::ResetTimeout,
            VirtioError::FeatureMissing => Self::FeatureMissing,
        }
    }
}

impl From<VirtioMmioError> for TransportError {
    fn from(value: VirtioMmioError) -> Self {
        match value {
            VirtioMmioError::BadMagic => Self::BadMagic,
            VirtioMmioError::BadVersion => Self::BadVersion,
            VirtioMmioError::ResetTimeout => Self::ResetTimeout,
            VirtioMmioError::FeatureMissing => Self::FeatureMissing,
        }
    }
}

pub enum VirtioTransport {
    Pci(VirtioPci),
    ModernPci(super::modern_pci::VirtioModernPci),
    #[allow(dead_code)] // TASK-15: MMIO device wiring follows.
    Mmio(VirtioMmio),
}

impl VirtioTransport {
    pub fn begin(&mut self, accepted: u32, required: u32) -> Result<u32, TransportError> {
        match self {
            Self::Pci(t) => Ok(t.begin(accepted, required)?),
            Self::ModernPci(t) => return t.begin(accepted, required).map_err(|e| match e { crate::drivers::framework::driver::DriverError::Timeout => TransportError::ResetTimeout, crate::drivers::framework::driver::DriverError::Unsupported => TransportError::FeatureMissing, _ => TransportError::FeatureMissing }),
            Self::Mmio(t) => Ok(t.begin(accepted, required)?),
        }
    }

    pub fn queue_max_size(&self, index: u16) -> u16 {
        match self {
            Self::Pci(t) => t.queue_max_size(index),
            Self::ModernPci(t) => t.queue_max_size(index),
            Self::Mmio(t) => t.queue_max_size(index),
        }
    }

    pub fn setup_queue(&self, index: u16, queue: &super::queue::VirtQueue) {
        match self {
            Self::Pci(t) => t.set_queue_pfn(index, (queue.phys_addr() >> 12) as u32),
            Self::ModernPci(t) => t.setup_queue(index, queue),
            Self::Mmio(t) => t.set_queue(index, queue.size(), queue.desc_addr(), queue.avail_addr(), queue.used_addr()),
        }
    }

    pub fn notify(&self, index: u16) {
        match self {
            Self::Pci(t) => t.notify(index),
            Self::ModernPci(t) => t.notify(index),
            Self::Mmio(t) => t.notify(index),
        }
    }

    pub fn driver_ok(&self) {
        match self {
            Self::Pci(t) => t.driver_ok(),
            Self::ModernPci(t) => t.driver_ok(),
            Self::Mmio(t) => t.driver_ok(),
        }
    }

    pub fn mark_failed(&mut self) {
        match self {
            Self::Pci(t) => t.mark_failed(),
            Self::ModernPci(t) => t.mark_failed(),
            Self::Mmio(t) => t.mark_failed(),
        }
    }
}