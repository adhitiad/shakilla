// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! virtio-blk driver over the legacy virtio PCI transport.
//!
//! One request is outstanding at a time: a three-descriptor chain carries the
//! request header, one 512-byte data sector and the status byte, all inside one
//! DMA page. The completion is polled, matching the polled style of the other
//! block drivers in this kernel.
//!
//! Single instance: `INSTANCE` holds the only controller this driver manages.
//! The scratch QEMU disk is the test device; the driver proves itself with a
//! write/read-back of the last sector at boot (`VIRTIO_BLK_OK`).

use super::pci::{VirtioError, VirtioPci};
use super::queue::{Buffer, VirtQueue, DESC_F_WRITE};
use crate::drivers::framework::device::{Device, Match};
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::{Driver, DriverError};
use spin::Mutex;

/// PCI vendor of virtio devices.
const VIRTIO_VENDOR: u16 = 0x1AF4;
/// Legacy/transitional virtio-blk PCI device ID.
const VIRTIO_BLK_LEGACY_ID: u16 = 0x1001;
/// `VIRTIO_BLK_F_RO`: the device is read-only.
const FEATURE_RO: u32 = 1 << 5;
/// No optional feature is needed for single-sector synchronous requests.
const ACCEPTED_FEATURES: u32 = 0;
const REQUIRED_FEATURES: u32 = 0;

const SECTOR_SIZE: usize = 512;
/// `virtio_blk_req` header: type, reserved, sector.
const HEADER_LEN: usize = 16;
const DATA_OFFSET: usize = HEADER_LEN;
const STATUS_OFFSET: usize = DATA_OFFSET + SECTOR_SIZE;
/// One page holds header, data and status with room to spare.
const REQUEST_BYTES: usize = 4096;
/// Request types from the virtio block specification.
const REQ_IN: u32 = 0;
const REQ_OUT: u32 = 1;
/// Approximate completion timeout in spin iterations (interrupts are off
/// during boot, so a counter is the only timeout source).
const WAIT_SPINS: u32 = 20_000_000;
/// The legacy queue address register is a 32-bit PFN, so rings must stay
/// below 2^44 bytes of physical address.
const PFN_ADDRESS_LIMIT: u64 = 1 << 44;
/// Sanity cap on the device-reported queue size.
const MAX_QUEUE_SIZE: u16 = 4096;

pub struct VirtioBlkDriver;

pub static VIRTIO_BLK_DRIVER: VirtioBlkDriver = VirtioBlkDriver;

static INSTANCE: Mutex<Option<VirtioBlk>> = Mutex::new(None);

struct VirtioBlk {
    pci: VirtioPci,
    queue: VirtQueue,
    request: DmaBuffer,
    capacity: u64,
    read_only: bool,
}

impl VirtioBlk {
    fn init(io: u16, max_addr: u64) -> Result<Self, DriverError> {
        let mut pci = VirtioPci::new(io);
        let offered = pci
            .begin(ACCEPTED_FEATURES, REQUIRED_FEATURES)
            .map_err(map_virtio)?;
        let queue_size = pci.queue_max_size(0);
        if queue_size == 0 || queue_size > MAX_QUEUE_SIZE {
            pci.mark_failed();
            return Err(DriverError::Unsupported);
        }
        let limit = max_addr.min(PFN_ADDRESS_LIMIT);
        let queue = match VirtQueue::new(queue_size, limit) {
            Ok(queue) => queue,
            Err(error) => {
                pci.mark_failed();
                return Err(error);
            }
        };
        pci.set_queue_pfn(0, (queue.phys_addr() >> 12) as u32);
        pci.driver_ok();
        let capacity = pci.read_config_u64(0);
        let request = DmaBuffer::new(REQUEST_BYTES, limit).map_err(|_| DriverError::DmaFailure)?;
        Ok(Self {
            pci,
            queue,
            request,
            capacity,
            read_only: offered & FEATURE_RO != 0,
        })
    }

    /// Issue one synchronous request for a single sector.
    fn request(
        &mut self,
        kind: u32,
        sector: u64,
        data: &mut [u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        if sector >= self.capacity {
            return Err(DriverError::Internal("virtio-blk-range"));
        }
        let request_phys = self.request.phys_addr();
        {
            let buffer = self.request.as_mut_slice();
            buffer[0..4].copy_from_slice(&kind.to_le_bytes());
            buffer[4..8].copy_from_slice(&0u32.to_le_bytes());
            buffer[8..HEADER_LEN].copy_from_slice(&sector.to_le_bytes());
            buffer[STATUS_OFFSET] = 0xFF;
            if kind == REQ_OUT {
                buffer[DATA_OFFSET..DATA_OFFSET + SECTOR_SIZE].copy_from_slice(data);
            }
        }
        let data_flags = if kind == REQ_IN { DESC_F_WRITE } else { 0 };
        let head = self.queue.prepare(&[
            Buffer {
                addr: request_phys,
                len: HEADER_LEN as u32,
                flags: 0,
            },
            Buffer {
                addr: request_phys + DATA_OFFSET as u64,
                len: SECTOR_SIZE as u32,
                flags: data_flags,
            },
            Buffer {
                addr: request_phys + STATUS_OFFSET as u64,
                len: 1,
                flags: DESC_F_WRITE,
            },
        ])?;
        self.queue.publish(head);
        self.pci.notify(0);
        let used_id = match self.queue.wait_used(WAIT_SPINS) {
            Ok(id) => id,
            Err(error) => {
                // A late completion would DMA into buffers we may later free;
                // quiesce the device before reporting the timeout.
                let _ = self.recover();
                return Err(error);
            }
        };
        self.pci.ack_interrupt();
        if used_id != head {
            return Err(DriverError::Internal("virtio-blk-used-id"));
        }
        match self.request.as_slice()[STATUS_OFFSET] {
            0 => {}
            1 => return Err(DriverError::BusError),
            2 => return Err(DriverError::Unsupported),
            _ => return Err(DriverError::Internal("virtio-blk-status")),
        }
        if kind == REQ_IN {
            data.copy_from_slice(&self.request.as_slice()[DATA_OFFSET..DATA_OFFSET + SECTOR_SIZE]);
        }
        Ok(())
    }

    /// Reset and re-arm the device with the existing queue memory.
    fn recover(&mut self) -> Result<(), DriverError> {
        self.pci
            .begin(ACCEPTED_FEATURES, REQUIRED_FEATURES)
            .map_err(map_virtio)?;
        self.queue.rearm();
        self.pci.set_queue_pfn(0, (self.queue.phys_addr() >> 12) as u32);
        self.pci.driver_ok();
        Ok(())
    }

    /// Prove the device works: write a pattern to the last sector and read it
    /// back (read-only devices only read), then check the range guard.
    fn selftest(&mut self) -> Result<(), DriverError> {
        if self.capacity == 0 {
            return Err(DriverError::NoDevice);
        }
        if self.read_only {
            let mut data = [0u8; SECTOR_SIZE];
            return self.request(REQ_IN, 0, &mut data);
        }
        let sector = self.capacity - 1;
        let mut pattern = [0u8; SECTOR_SIZE];
        for (index, byte) in pattern.iter_mut().enumerate() {
            *byte = (index as u8) ^ 0xA5;
        }
        self.request(REQ_OUT, sector, &mut pattern)?;
        let mut readback = [0u8; SECTOR_SIZE];
        self.request(REQ_IN, sector, &mut readback)?;
        if readback != pattern {
            return Err(DriverError::Internal("virtio-blk-readback"));
        }
        let mut data = [0u8; SECTOR_SIZE];
        if self.request(REQ_IN, self.capacity, &mut data)
            != Err(DriverError::Internal("virtio-blk-range"))
        {
            return Err(DriverError::Internal("virtio-blk-range-check"));
        }
        Ok(())
    }
}

impl Driver for VirtioBlkDriver {
    fn name(&self) -> &'static str {
        "virtio-blk"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciId {
            vendor: VIRTIO_VENDOR,
            device: VIRTIO_BLK_LEGACY_ID,
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.io_port_bar(0).is_some() {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, device: &Device) -> Result<(), DriverError> {
        match self.try_start(device) {
            Ok(()) => {
                crate::kprintln!("VIRTIO_BLK_OK");
                Ok(())
            }
            Err(error) => {
                crate::kprintln!("VIRTIO_BLK_FAIL {}", error.as_str());
                Err(error)
            }
        }
    }

    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(instance) = INSTANCE.lock().as_mut() {
            instance.pci.reset().map_err(map_virtio)?;
        }
        Ok(())
    }

    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(instance) = INSTANCE.lock().as_mut() {
            instance.recover()?;
            let mut data = [0u8; SECTOR_SIZE];
            instance.request(REQ_IN, 0, &mut data)?;
        }
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(mut instance) = INSTANCE.lock().take() {
            if instance.pci.reset().is_err() {
                instance.pci.mark_failed();
                return Err(DriverError::BusError);
            }
        }
        Ok(())
    }

    fn remove(&self, _device: &Device) {
        if let Some(mut instance) = INSTANCE.lock().take() {
            let _ = instance.pci.reset();
        }
    }
}

impl VirtioBlkDriver {
    /// Initialize, self-test and publish the controller. Runs without the
    /// instance lock held except for the final publication check.
    fn try_start(&self, device: &Device) -> Result<(), DriverError> {
        if INSTANCE.lock().is_some() {
            return Err(DriverError::ResourceBusy);
        }
        let io = device.io_port_bar(0).map(|(base, _)| base).ok_or(DriverError::NoDevice)?;
        let max_addr = device.dma_limit().unwrap_or(u64::MAX);
        let mut instance = VirtioBlk::init(io, max_addr)?;
        if let Err(error) = instance.selftest() {
            let _ = instance.pci.reset();
            return Err(error);
        }
        *INSTANCE.lock() = Some(instance);
        Ok(())
    }
}

fn map_virtio(error: VirtioError) -> DriverError {
    match error {
        VirtioError::ResetTimeout => DriverError::Timeout,
        VirtioError::FeatureMissing => DriverError::Unsupported,
    }
}

/// Get sector count for benchmark testing. Returns None if no virtio-blk device is active.
pub fn benchmark_sector_count() -> Option<u64> {
    INSTANCE.lock().as_ref().map(|c| c.capacity)
}

/// Read a sector for benchmark testing. Returns Ok(bytes) or Err(error_string).
pub fn benchmark_read(lba: u64) -> Result<[u8; SECTOR_SIZE], &'static str> {
    let mut instance = INSTANCE.lock();
    if let Some(ref mut controller) = *instance {
        let mut buf = [0u8; SECTOR_SIZE];
        controller.request(REQ_IN, lba, &mut buf)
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
        controller.request(REQ_OUT, lba, sector)
            .map(|_| ())
            .map_err(|_| "write-error")
    } else {
        Err("no-controller")
    }
}
