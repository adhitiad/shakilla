// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! virtio-mmio (v2) transport.
//!
//! MMIO register offsets follow the virtio spec (modern MMIO, version 2).
//! All accesses are 32-bit MMIO reads/writes to the device base.

use core::ptr::{read_volatile, write_volatile};

const MAGIC: usize = 0x000;
const VERSION: usize = 0x004;
const DEVICE_ID: usize = 0x008;
const HOST_FEATURES: usize = 0x010;
const HOST_FEATURES_SEL: usize = 0x014;
const GUEST_FEATURES: usize = 0x020;
const GUEST_FEATURES_SEL: usize = 0x024;
const QUEUE_SEL: usize = 0x030;
const QUEUE_NUM_MAX: usize = 0x034;
const QUEUE_NUM: usize = 0x038;
const QUEUE_READY: usize = 0x044;
const QUEUE_NOTIFY: usize = 0x050;
const INTERRUPT_STATUS: usize = 0x060;
const INTERRUPT_ACK: usize = 0x064;
const STATUS: usize = 0x070;
const QUEUE_DESC_LOW: usize = 0x080;
const QUEUE_DESC_HIGH: usize = 0x084;
const QUEUE_AVAIL_LOW: usize = 0x090;
const QUEUE_AVAIL_HIGH: usize = 0x094;
const QUEUE_USED_LOW: usize = 0x0A0;
const QUEUE_USED_HIGH: usize = 0x0A4;
const CONFIG: usize = 0x100;

pub const STATUS_ACKNOWLEDGE: u32 = 1;
pub const STATUS_DRIVER: u32 = 2;
pub const STATUS_DRIVER_OK: u32 = 4;
pub const STATUS_FAILED: u32 = 0x80;

const MMIO_MAGIC: u32 = 0x7472_6976; // "virt"

#[allow(dead_code)] // TASK-15: wired when a virtio-mmio device is exposed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VirtioMmioError {
    BadMagic,
    BadVersion,
    ResetTimeout,
    FeatureMissing,
}

#[allow(dead_code)] // TASK-15: wired when a virtio-mmio device is exposed.
/// virtio-mmio transport for one device.
pub struct VirtioMmio {
    base: usize,
}

#[allow(dead_code)] // TASK-15: wired when a virtio-mmio device is exposed.
impl VirtioMmio {
    /// # Safety
    /// `base` must be a valid, mapped virtio-mmio register base.
    pub unsafe fn new(base: usize) -> Result<Self, VirtioMmioError> {
        let dev = Self { base };
        if dev.read32(MAGIC) != MMIO_MAGIC {
            return Err(VirtioMmioError::BadMagic);
        }
        if dev.read32(VERSION) != 2 {
            return Err(VirtioMmioError::BadVersion);
        }
        Ok(dev)
    }

    fn read32(&self, offset: usize) -> u32 {
        let addr = crate::memory::frame::phys_to_virt((self.base + offset) as u64) as *const u32;
        unsafe { read_volatile(addr) }
    }

    fn write32(&self, offset: usize, value: u32) {
        let addr = crate::memory::frame::phys_to_virt((self.base + offset) as u64) as *mut u32;
        unsafe { write_volatile(addr, value) }
    }

    pub fn device_id(&self) -> u32 {
        self.read32(DEVICE_ID)
    }

    pub fn reset(&mut self) -> Result<(), VirtioMmioError> {
        self.write32(STATUS, 0);
        for _ in 0..1_000_000 {
            if self.read32(STATUS) == 0 {
                return Ok(());
            }
        }
        Err(VirtioMmioError::ResetTimeout)
    }

    pub fn begin(&mut self, accepted: u32, required: u32) -> Result<u32, VirtioMmioError> {
        self.reset()?;
        self.write32(STATUS, STATUS_ACKNOWLEDGE);
        self.write32(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER);
        self.write32(HOST_FEATURES_SEL, 0);
        let offered = self.read32(HOST_FEATURES);
        if offered & required != required {
            self.mark_failed();
            return Err(VirtioMmioError::FeatureMissing);
        }
        self.write32(GUEST_FEATURES_SEL, 0);
        self.write32(GUEST_FEATURES, offered & accepted);
        Ok(offered)
    }

    pub fn queue_max_size(&self, index: u16) -> u16 {
        self.write32(QUEUE_SEL, index as u32);
        self.read32(QUEUE_NUM_MAX) as u16
    }

    pub fn set_queue(&self, index: u16, size: u16, desc: u64, avail: u64, used: u64) {
        self.write32(QUEUE_SEL, index as u32);
        self.write32(QUEUE_NUM, size as u32);
        self.write32(QUEUE_DESC_LOW, desc as u32);
        self.write32(QUEUE_DESC_HIGH, (desc >> 32) as u32);
        self.write32(QUEUE_AVAIL_LOW, avail as u32);
        self.write32(QUEUE_AVAIL_HIGH, (avail >> 32) as u32);
        self.write32(QUEUE_USED_LOW, used as u32);
        self.write32(QUEUE_USED_HIGH, (used >> 32) as u32);
        self.write32(QUEUE_READY, 1);
    }

    pub fn notify(&self, index: u16) {
        self.write32(QUEUE_NOTIFY, index as u32);
    }

    pub fn driver_ok(&self) {
        self.write32(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_DRIVER_OK);
    }

    pub fn mark_failed(&mut self) {
        let status = self.read32(STATUS) | STATUS_FAILED;
        self.write32(STATUS, status);
    }

    pub fn ack_interrupt(&self) -> u32 {
        let status = self.read32(INTERRUPT_STATUS);
        self.write32(INTERRUPT_ACK, status);
        status
    }

    pub fn read_config_u32(&self, offset: usize) -> u32 {
        self.read32(CONFIG + offset)
    }
}