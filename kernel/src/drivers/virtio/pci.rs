// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Legacy virtio PCI transport (virtio 0.9.5, I/O BAR layout).
//!
//! Register offsets are relative to the I/O BAR base:
//! `0x00` device features (r), `0x04` guest features (w), `0x08` queue
//! address (w, PFN), `0x0C` queue size (r), `0x0E` queue select (w),
//! `0x10` queue notify (w), `0x12` status (rw), `0x13` ISR (r), `0x14`
//! device-specific configuration.

use crate::arch::{inb, inl, inw, outb, outl, outw};

const DEVICE_FEATURES: u16 = 0x00;
const GUEST_FEATURES: u16 = 0x04;
const QUEUE_ADDRESS: u16 = 0x08;
const QUEUE_SIZE: u16 = 0x0C;
const QUEUE_SELECT: u16 = 0x0E;
const QUEUE_NOTIFY: u16 = 0x10;
const STATUS: u16 = 0x12;
const ISR: u16 = 0x13;
const DEVICE_CONFIG: u16 = 0x14;

pub const STATUS_ACKNOWLEDGE: u8 = 1;
pub const STATUS_DRIVER: u8 = 2;
pub const STATUS_DRIVER_OK: u8 = 4;
pub const STATUS_FAILED: u8 = 0x80;

/// Transport failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VirtioError {
    /// The device never reported status 0 after a reset.
    ResetTimeout,
    /// A feature bit the driver requires was not offered.
    FeatureMissing,
}

/// Legacy virtio PCI transport for one device.
pub struct VirtioPci {
    io: u16,
}

impl VirtioPci {
    pub const fn new(io: u16) -> Self {
        Self { io }
    }

    fn read8(&self, offset: u16) -> u8 {
        // SAFETY: `io` is the device's I/O BAR base granted by the registry.
        unsafe { inb(self.io + offset) }
    }

    fn read16(&self, offset: u16) -> u16 {
        // SAFETY: as `read8`.
        unsafe { inw(self.io + offset) }
    }

    fn read32(&self, offset: u16) -> u32 {
        // SAFETY: as `read8`.
        unsafe { inl(self.io + offset) }
    }

    fn write8(&self, offset: u16, value: u8) {
        // SAFETY: as `read8`.
        unsafe { outb(self.io + offset, value) }
    }

    fn write16(&self, offset: u16, value: u16) {
        // SAFETY: as `read8`.
        unsafe { outw(self.io + offset, value) }
    }

    fn write32(&self, offset: u16, value: u32) {
        // SAFETY: as `read8`.
        unsafe { outl(self.io + offset, value) }
    }

    /// Reset the device and wait until it reports status 0.
    pub fn reset(&mut self) -> Result<(), VirtioError> {
        self.write8(STATUS, 0);
        for _ in 0..1_000_000 {
            if self.read8(STATUS) == 0 {
                return Ok(());
            }
        }
        Err(VirtioError::ResetTimeout)
    }

    /// Start the driver handshake and negotiate features.
    ///
    /// Every bit in `required` must be offered or the device is marked
    /// Failed. `accepted` bits are enabled only when the device offers them.
    pub fn begin(&mut self, accepted: u32, required: u32) -> Result<u32, VirtioError> {
        self.reset()?;
        self.write8(STATUS, STATUS_ACKNOWLEDGE);
        self.write8(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER);
        let offered = self.read32(DEVICE_FEATURES);
        if offered & required != required {
            self.mark_failed();
            return Err(VirtioError::FeatureMissing);
        }
        self.write32(GUEST_FEATURES, offered & accepted);
        Ok(offered)
    }

    /// Maximum queue size of `index`, or 0 when the queue does not exist.
    pub fn queue_max_size(&self, index: u16) -> u16 {
        self.write16(QUEUE_SELECT, index);
        self.read16(QUEUE_SIZE)
    }

    /// Publish the physical page frame number of a queue's ring memory.
    pub fn set_queue_pfn(&self, index: u16, pfn: u32) {
        self.write16(QUEUE_SELECT, index);
        self.write32(QUEUE_ADDRESS, pfn);
    }

    /// Tell the device that queue `index` has new buffers.
    pub fn notify(&self, index: u16) {
        self.write16(QUEUE_NOTIFY, index);
    }

    /// Finish the handshake: the device may now use the queues.
    pub fn driver_ok(&self) {
        self.write8(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_DRIVER_OK);
    }

    /// Mark the device as failed so the host knows the driver gave up.
    pub fn mark_failed(&mut self) {
        let status = self.read8(STATUS) | STATUS_FAILED;
        self.write8(STATUS, status);
    }

    /// Acknowledge the device's interrupt status (read-to-clear).
    pub fn ack_interrupt(&self) {
        let _ = self.read8(ISR);
    }

    /// Read a device-specific configuration field as a little-endian u64.
    pub fn read_config_u64(&self, offset: u16) -> u64 {
        let low = self.read32(DEVICE_CONFIG + offset) as u64;
        let high = self.read32(DEVICE_CONFIG + offset + 4) as u64;
        low | (high << 32)
    }
}
