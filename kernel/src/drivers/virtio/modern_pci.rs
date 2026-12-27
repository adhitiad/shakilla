// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Minimal modern virtio PCI transport (virtio 1.0, capability-based MMIO).

use crate::arch::pci::{pci_read_byte, pci_read_dword};
use crate::drivers::framework::device::Device;
use crate::drivers::framework::driver::DriverError;
use core::ptr::{read_volatile, write_volatile};

const CAP_VNDR: u8 = 0x09;
const CFG_COMMON: u8 = 1;
const CFG_NOTIFY: u8 = 2;
const CFG_ISR: u8 = 3;
const CFG_DEVICE: u8 = 4;

const STATUS_ACKNOWLEDGE: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_DRIVER_OK: u8 = 4;
const STATUS_FAILED: u8 = 0x80;

#[derive(Clone, Copy, Default)]
struct Cap {
    bar: u8,
    offset: u32,
    notify_off_multiplier: u32,
}

pub struct VirtioModernPci {
    common: usize,
    notify: usize,
    notify_off_multiplier: u32,
}

impl VirtioModernPci {
    pub fn new(device: &Device) -> Result<Self, DriverError> {
        let addr = device.id.pci.ok_or(DriverError::Unsupported)?;
        let mut common = Cap::default();
        let mut notify = Cap::default();
        
        let mut found_common = false;
        let mut found_notify = false;
        let mut cap_ptr = (pci_read_byte(addr.bus, addr.device, addr.function, 0x34) & !3) as u16;
        for _ in 0..64 {
            if cap_ptr == 0 { break; }
            let id = pci_read_byte(addr.bus, addr.device, addr.function, cap_ptr);
            let next = (pci_read_byte(addr.bus, addr.device, addr.function, cap_ptr + 1) & !3) as u16;
            if id == CAP_VNDR {
                let cfg_type = pci_read_byte(addr.bus, addr.device, addr.function, cap_ptr + 3);
                let bar = pci_read_byte(addr.bus, addr.device, addr.function, cap_ptr + 4);
                let offset = pci_read_dword(addr.bus, addr.device, addr.function, cap_ptr + 8);
                let mut cap = Cap { bar, offset, notify_off_multiplier: 0 };
                if cfg_type == CFG_NOTIFY {
                    cap.notify_off_multiplier = pci_read_dword(addr.bus, addr.device, addr.function, cap_ptr + 16);
                }
                match cfg_type {
                    CFG_COMMON => { common = cap; found_common = true; }
                    CFG_NOTIFY => { notify = cap; found_notify = true; }
                    CFG_ISR | CFG_DEVICE => {}
                    _ => {}
                }
            }
            cap_ptr = next;
        }
        if !found_common || !found_notify {
            return Err(DriverError::Unsupported);
        }
        Ok(Self {
            common: map_bar(device, common.bar, common.offset)?,
            notify: map_bar(device, notify.bar, notify.offset)?,
            notify_off_multiplier: notify.notify_off_multiplier,
        })
    }

    fn common8(&self, off: usize) -> u8 { unsafe { read_volatile((self.common + off) as *const u8) } }
    fn common16(&self, off: usize) -> u16 { unsafe { read_volatile((self.common + off) as *const u16) } }
    fn common32(&self, off: usize) -> u32 { unsafe { read_volatile((self.common + off) as *const u32) } }
    fn w8(&self, off: usize, v: u8) { unsafe { write_volatile((self.common + off) as *mut u8, v) } }
    fn w16(&self, off: usize, v: u16) { unsafe { write_volatile((self.common + off) as *mut u16, v) } }
    fn w32(&self, off: usize, v: u32) { unsafe { write_volatile((self.common + off) as *mut u32, v) } }

    pub fn begin(&mut self, accepted: u32, required: u32) -> Result<u32, DriverError> {
        self.reset();
        self.w8(20, STATUS_ACKNOWLEDGE); // device_status
        self.w8(20, STATUS_ACKNOWLEDGE | STATUS_DRIVER);
        self.w32(0, 0); // device_feature_select
        let offered = self.common32(4);
        if offered & required != required {
            self.mark_failed();
            return Err(DriverError::Unsupported);
        }
        self.w32(8, 0); // driver_feature_select
        self.w32(12, offered & accepted);
        self.w8(20, STATUS_ACKNOWLEDGE | STATUS_DRIVER | 8 /* FEATURES_OK */);
        if self.common8(20) & 8 == 0 {
            self.mark_failed();
            return Err(DriverError::Unsupported);
        }
        Ok(offered)
    }

    fn reset(&mut self) {
        self.w8(20, 0);
        for _ in 0..1_000_000 {
            if self.common8(20) == 0 { return; }
        }
    }

    pub fn queue_max_size(&self, index: u16) -> u16 {
        self.w16(22, index); // queue_select
        self.common16(24) // queue_size (max)
    }

    pub fn setup_queue(&self, index: u16, queue: &super::queue::VirtQueue) {
        self.w16(22, index);
        self.w16(26, queue.size());
        let d = queue.desc_addr();
        let a = queue.avail_addr();
        let u = queue.used_addr();
        self.w32(32, d as u32); self.w32(36, (d >> 32) as u32);
        self.w32(40, a as u32); self.w32(44, (a >> 32) as u32);
        self.w32(48, u as u32); self.w32(52, (u >> 32) as u32);
        self.w16(28, 1); // queue_enable
    }

    pub fn notify(&self, index: u16) {
        self.w16(22, index);
        let off = self.common16(30) as u32; // queue_notify_off
        let addr = self.notify + (off * self.notify_off_multiplier) as usize;
        unsafe { write_volatile(addr as *mut u16, index); }
    }

    pub fn driver_ok(&self) {
        self.w8(20, STATUS_ACKNOWLEDGE | STATUS_DRIVER | 8 | STATUS_DRIVER_OK);
    }

    pub fn mark_failed(&self) {
        self.w8(20, self.common8(20) | STATUS_FAILED);
    }
}

fn map_bar(device: &Device, bar: u8, offset: u32) -> Result<usize, DriverError> {
    let (base, _len) = device.mmio_bar(bar).ok_or(DriverError::Unsupported)?;
    Ok(crate::memory::frame::phys_to_virt(base + offset as u64) as usize)
}