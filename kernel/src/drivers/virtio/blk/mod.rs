// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! virtio-blk driver over the legacy virtio PCI transport.
//!
//! The synchronous path issues one three-descriptor chain at a time in a
//! single DMA page and is used for the boot self-test and direct benchmarks.
//! The asynchronous path adds up to `block_io::MAX_QUEUE_DEPTH` independent
//! request slots, each with its own DMA page and fixed descriptor head, so
//! several requests can be in flight on the single legacy virtqueue. The
//! completion is polled, matching the polled style of the other block drivers.
//!
//! Single instance: `INSTANCE` holds the only controller this driver manages.
//! The scratch QEMU disk is the test device; the driver proves itself with a
//! write/read-back of the last sector at boot (`VIRTIO_BLK_OK`).

mod async_io;
mod read_ahead;

use super::pci::{VirtioError, VirtioPci};
use super::queue::{Buffer, VirtQueue, DESC_F_WRITE};
use crate::block_io::MAX_QUEUE_DEPTH;
use crate::drivers::framework::device::{Device, Match};
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::{Driver, DriverError};
use alloc::vec::Vec;
use spin::Mutex;

pub use async_io::VIRTIO_BLOCK_DEVICE;
pub use read_ahead::ReadAheadStats;
use async_io::{create_slots, AsyncSlot};
use read_ahead::ReadAhead;

/// PCI vendor of virtio devices.
const VIRTIO_VENDOR: u16 = 0x1AF4;
/// Legacy/transitional virtio-blk PCI device ID.
const VIRTIO_BLK_LEGACY_ID: u16 = 0x1001;
/// `VIRTIO_BLK_F_RO`: the device is read-only.
const FEATURE_RO: u32 = 1 << 5;
/// `VIRTIO_BLK_F_FLUSH`: device can flush write cache.
const FEATURE_FLUSH: u32 = 1 << 9;
/// Flush is accepted when offered; no feature is required.
const ACCEPTED_FEATURES: u32 = FEATURE_FLUSH;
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
const REQ_FLUSH: u32 = 4;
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
    slots: Vec<AsyncSlot>,
    capacity: u64,
    read_only: bool,
    supports_flush: bool,
    ra: ReadAhead,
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
        let max_slots = ((queue_size as usize) / 3).min(MAX_QUEUE_DEPTH);
        let slots = match create_slots(max_slots, limit) {
            Ok(slots) => slots,
            Err(error) => {
                pci.mark_failed();
                return Err(error);
            }
        };
        let request = match DmaBuffer::new(REQUEST_BYTES, limit) {
            Ok(request) => request,
            Err(_) => {
                pci.mark_failed();
                return Err(DriverError::DmaFailure);
            }
        };
        pci.set_queue_pfn(0, (queue.phys_addr() >> 12) as u32);
        pci.driver_ok();
        let capacity = pci.read_config_u64(0);
        Ok(Self {
            pci,
            queue,
            request,
            slots,
            capacity,
            read_only: offered & FEATURE_RO != 0,
            supports_flush: offered & FEATURE_FLUSH != 0,
            ra: ReadAhead::new(),
        })
    }

    /// Issue one synchronous request for a single sector.
    ///
    /// This path reuses descriptor chain 0 and must not overlap asynchronous
    /// submissions; callers either drain the queue or hold the driver lock.
    pub(crate) fn request(
        &mut self,
        kind: u32,
        sector: u64,
        data: &mut [u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        if self.has_pending_async() {
            return Err(DriverError::ResourceBusy);
        }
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

    fn read_sector_cached(&mut self, lba: u64) -> Result<[u8; SECTOR_SIZE], &'static str> {
        if ReadAhead::enabled() {
            if let Some(data) = self.ra.try_read(lba) {
                let _ = self.ra.note_sequential(lba);
                return Ok(data);
            }
        }
        let mut buf = [0u8; SECTOR_SIZE];
        self.request(REQ_IN, lba, &mut buf).map_err(|_| "read-error")?;
        if ReadAhead::enabled() {
            self.ra.note_miss();
            self.ra.insert(lba, &buf, false);
            let do_prefetch = self.ra.note_sequential(lba);
            if do_prefetch {
                for offset in 1..=read_ahead::PREFETCH_SECTORS {
                    let next = lba.saturating_add(offset);
                    if !self.ra.should_prefetch(next, self.capacity) {
                        continue;
                    }
                    let mut p = [0u8; SECTOR_SIZE];
                    if self.request(REQ_IN, next, &mut p).is_err() {
                        break;
                    }
                    self.ra.stats.prefetch_issued = self.ra.stats.prefetch_issued.saturating_add(1);
                    self.ra.insert(next, &p, true);
                }
            }
        }
        Ok(buf)
    }

    fn write_sector_cached(&mut self, lba: u64, sector: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        self.request(REQ_OUT, lba, sector).map_err(|_| "write-error")?;
        self.ra.invalidate(lba);
        Ok(())
    }

    /// Issue a synchronous flush when the device advertises VIRTIO_BLK_F_FLUSH.
    fn flush(&mut self) -> Result<(), DriverError> {
        if self.has_pending_async() {
            return Err(DriverError::ResourceBusy);
        }
        if !self.supports_flush {
            return Err(DriverError::Unsupported);
        }
        let request_phys = self.request.phys_addr();
        {
            let buffer = self.request.as_mut_slice();
            buffer[0..4].copy_from_slice(&REQ_FLUSH.to_le_bytes());
            buffer[4..8].copy_from_slice(&0u32.to_le_bytes());
            buffer[8..HEADER_LEN].copy_from_slice(&0u64.to_le_bytes());
            buffer[STATUS_OFFSET] = 0xFF;
        }
        let head = self.queue.prepare(&[
            Buffer {
                addr: request_phys,
                len: HEADER_LEN as u32,
                flags: 0,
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
                let _ = self.recover();
                return Err(error);
            }
        };
        self.pci.ack_interrupt();
        if used_id != head {
            return Err(DriverError::Internal("virtio-blk-used-id"));
        }
        match self.request.as_slice()[STATUS_OFFSET] {
            0 => Ok(()),
            1 => Err(DriverError::BusError),
            2 => Err(DriverError::Unsupported),
            _ => Err(DriverError::Internal("virtio-blk-status")),
        }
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
        if self.supports_flush {
            self.flush()?;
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

/// Number of asynchronous request slots currently available, or `None` when
/// no virtio-blk device is active.
pub fn async_queue_depth() -> Option<usize> {
    INSTANCE.lock().as_ref().map(|c| c.async_slot_count())
}

/// Read a sector for benchmark testing. Returns Ok(bytes) or Err(error_string).
pub fn benchmark_read(lba: u64) -> Result<[u8; SECTOR_SIZE], &'static str> {
    let mut instance = INSTANCE.lock();
    let Some(ref mut controller) = *instance else {
        return Err("no-controller");
    };
    controller.read_sector_cached(lba)
}

/// Read a sector bypassing the read-ahead cache. Used for volume reads after
/// writes, to guarantee we see freshly written data rather than stale cache.
pub fn benchmark_read_raw(lba: u64) -> Result<[u8; SECTOR_SIZE], &'static str> {
    let mut instance = INSTANCE.lock();
    let Some(ref mut controller) = *instance else {
        return Err("no-controller");
    };
    let mut buf = [0u8; SECTOR_SIZE];
    controller.request(REQ_IN, lba, &mut buf).map_err(|_| "read-error")?;
    Ok(buf)
}

/// Write a sector for benchmark testing. Returns Ok(()) or Err(error_string).
pub fn benchmark_write(lba: u64, sector: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
    let mut instance = INSTANCE.lock();
    let Some(ref mut controller) = *instance else {
        return Err("no-controller");
    };
    controller.write_sector_cached(lba, sector)
}

/// Flush the virtio-blk device write cache. Returns Ok(()) or Err(error_string).
pub fn benchmark_flush() -> Result<(), &'static str> {
    let mut instance = INSTANCE.lock();
    let Some(ref mut controller) = *instance else {
        return Err("no-controller");
    };
    controller.flush().map_err(|_| "flush-error")
}

/// Read-ahead metrics snapshot for benchmarks.
pub fn read_ahead_stats() -> Option<ReadAheadStats> {
    INSTANCE.lock().as_ref().map(|c| c.ra.stats)
}

/// Enable/disable read-ahead for A/B benchmarks.
pub fn set_read_ahead_enabled(enabled: bool) {
    ReadAhead::set_enabled(enabled);
}

/// Reset read-ahead stats/counters.
pub fn reset_read_ahead_stats() {
    if let Some(controller) = INSTANCE.lock().as_mut() {
        controller.ra = ReadAhead::new();
    }
}
