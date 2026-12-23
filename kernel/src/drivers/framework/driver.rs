// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Driver lifecycle contract.

use super::device::Device;

/// Failure reported by a driver lifecycle callback.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DriverError {
    /// The device the driver expected is absent or did not answer.
    NoDevice,
    /// The device exists but this driver does not support it.
    Unsupported,
    /// The device did not complete an operation in time.
    Timeout,
    /// A bus transaction (PCI, USB, ATA) failed.
    BusError,
    /// A required resource is owned by another driver.
    ResourceBusy,
    /// A DMA buffer could not be allocated or mapped.
    DmaFailure,
    /// Driver-specific reason; the string is a stable diagnostic tag.
    Internal(&'static str),
}

impl DriverError {
    /// Stable short tag used in logs and the support matrix.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoDevice => "no-device",
            Self::Unsupported => "unsupported",
            Self::Timeout => "timeout",
            Self::BusError => "bus-error",
            Self::ResourceBusy => "resource-busy",
            Self::DmaFailure => "dma-failure",
            Self::Internal(reason) => reason,
        }
    }
}

/// Lifecycle contract every driver implements.
///
/// The registry serializes calls per device:
///
/// - `probe` only inspects: it reads identification registers and validates
///   that the device is present. It must not claim resources or start the
///   device.
/// - `start` acquires the hardware: it programs the controller, registers
///   interrupts and allocates DMA memory.
/// - `suspend` quiesces the device before sleep and must be reversible with
///   `resume`; both may fail and are then recorded on the device.
/// - `stop` releases the hardware started by `start`, including IRQ
///   registrations and DMA buffers.
/// - `remove` releases anything `start` acquired that outlives `stop`.
///
/// Implementations run in kernel context. During boot interrupts are
/// disabled; after boot the registry is only driven from thread context.
pub trait Driver: Sync {
    /// Unique driver name used in the registry and the support matrix.
    fn name(&self) -> &'static str;
    /// Whether this driver supports `device`.
    fn matches(&self, device: &Device) -> bool;
    /// Inspect the device without claiming it.
    fn probe(&self, device: &Device) -> Result<(), DriverError>;
    /// Claim and initialize the device.
    fn start(&self, device: &Device) -> Result<(), DriverError>;
    /// Quiesce the device for sleep.
    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        Ok(())
    }
    /// Restore the device after sleep.
    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        Ok(())
    }
    /// Release the hardware.
    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        Ok(())
    }
    /// Final cleanup after `stop` or removal.
    fn remove(&self, _device: &Device) {}
}
