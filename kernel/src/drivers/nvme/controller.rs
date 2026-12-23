// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! NVMe controller: admin commands, I/O queue creation and sector transfers.
//!
//! Flow: disable the controller, set up the admin queue pair, enable it, read
//! the namespace geometry with Identify, then create one I/O queue pair.
//! One request is outstanding at a time and one 512-byte sector is transferred
//! per request through a single PRP entry.

use super::queue::{write_u16, write_u32, write_u64, write_u8, QueuePair};
use super::registers;
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;
use core::sync::atomic::{AtomicBool, Ordering};

const ADMIN_QUEUE_SIZE: u16 = 8;
const IO_QUEUE_SIZE: u16 = 8;
const IO_QUEUE_ID: u32 = 1;
const NAMESPACE_ID: u32 = 1;
const SECTOR_SIZE: usize = 512;

const ADMIN_CREATE_SQ: u8 = 0x01;
const ADMIN_CREATE_CQ: u8 = 0x05;
const ADMIN_IDENTIFY: u8 = 0x06;
const IO_WRITE: u8 = 0x01;
const IO_READ: u8 = 0x02;
/// Identify namespace data structure (CNS 0x00; 0x01 is the controller).
const CNS_NAMESPACE: u32 = 0;

/// One NVMe controller with an admin and one I/O queue pair.
pub struct NvmeController {
    bar0: u64,
    admin: QueuePair,
    io: QueuePair,
    /// Identify buffer and one-sector payload (4 KiB page).
    buffer: DmaBuffer,
    capacity: u64,
    /// MSI-X vector used by the I/O completion queue.
    io_vector: u8,
    /// Once MSI-X is live, completions wait for the interrupt instead of
    /// polling the completion ring.
    interrupt_driven: bool,
}

/// Completion interrupt of the I/O queue: the handler only records it, the
/// completion entry stays in the queue for the polling path.
static MSI_FIRED: AtomicBool = AtomicBool::new(false);

pub fn msi_handler() {
    MSI_FIRED.store(true, Ordering::SeqCst);
}

/// Wait for an interrupt in a bounded window with interrupts enabled.
///
/// `sti; hlt` is the atomic idle sequence (an interrupt is accepted between
/// them); the 100 Hz PIT guarantees a wakeup at least every 10 ms, so the wait
/// cannot hang even when the MSI never arrives.
fn wait_for_msi(spins: u32) -> bool {
    for _ in 0..spins {
        if MSI_FIRED.swap(false, Ordering::SeqCst) {
            return true;
        }
        NvmeController::idle_once();
    }
    false
}

/// Bounded number of `sti; hlt` iterations (~10 ms each).
const MSI_WAIT_SPINS: u32 = 100;

impl NvmeController {
    pub fn new(bar0: u64, max_addr: u64, io_vector: u8) -> Result<Self, DriverError> {
        // The driver assumes the minimum page size is 4 KiB (MPSMIN = 0).
        if registers::min_page_shift(bar0) > 12 {
            crate::kprintln!(
                "[nvme] controller page shift {} is larger than 4 KiB",
                registers::min_page_shift(bar0)
            );
            return Err(DriverError::Unsupported);
        }
        // Admin and I/O queues are fixed at 8 entries; a controller that
        // cannot hold that many is rejected instead of silently misprogrammed.
        if registers::max_queue_entries(bar0) < IO_QUEUE_SIZE {
            return Err(DriverError::Unsupported);
        }
        registers::disable(bar0)?;
        let admin_size = ADMIN_QUEUE_SIZE;
        let admin = QueuePair::new(bar0, 0, admin_size, max_addr)?;
        let buffer = DmaBuffer::new(4096, max_addr).map_err(|_| DriverError::DmaFailure)?;
        let aqa = (admin_size as u32 - 1) | (((admin_size as u32) - 1) << 16);
        registers::enable(bar0, aqa, admin.sq_phys(), admin.cq_phys())?;
        let io = QueuePair::new(bar0, IO_QUEUE_ID as u16, IO_QUEUE_SIZE, max_addr)?;
        let mut controller = Self {
            bar0,
            admin,
            io,
            buffer,
            capacity: 0,
            io_vector,
            interrupt_driven: false,
        };
        if let Err(error) = controller.identify_namespace() {
            let _ = controller.quiesce();
            return Err(error);
        }
        if let Err(error) = controller.create_io_queues() {
            let _ = controller.quiesce();
            return Err(error);
        }
        Ok(controller)
    }

    /// MSI-X vector owned by this controller.
    pub fn io_vector(&self) -> u8 {
        self.io_vector
    }

    /// Capacity in 512-byte sectors.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    fn identify_namespace(&mut self) -> Result<(), DriverError> {
        let data = self.buffer.phys_addr();
        self.admin_command(ADMIN_IDENTIFY, NAMESPACE_ID, CNS_NAMESPACE, 0, data)?;
        let identify = self.buffer.as_slice();
        let blocks = read_u64(identify, 0);
        if blocks == 0 {
            return Err(DriverError::NoDevice);
        }
        // FLBAS bits 3:0 select the active LBA format; LBAF entries start at
        // offset 128 and carry LBADS in bits 23:16.
        let format = (identify[26] & 0xF) as usize;
        let lba_data_size = identify[128 + format * 4 + 2];
        // Only 512-byte logical blocks are handled by the transfer path.
        if lba_data_size != 9 {
            return Err(DriverError::Unsupported);
        }
        self.capacity = blocks;
        Ok(())
    }

    fn create_io_queues(&mut self) -> Result<(), DriverError> {
        let size = (IO_QUEUE_SIZE - 1) as u32;
        let cdw10 = IO_QUEUE_ID | (size << 16);
        // PRP1 of both admin commands carries the queue memory address.
        let cq_addr = self.io.cq_phys();
        let sq_addr = self.io.sq_phys();
        // Completion queue with interrupts enabled. CDW11 bits 31:16 carry the
        // MSI-X *table entry index*, not the CPU vector: entry 0 is the one
        // programmed with our vector in the table. The submission queue is
        // bound to this completion queue.
        let cq_flags = 1 | (1 << 1);
        self.admin_command(ADMIN_CREATE_CQ, 0, cdw10, cq_flags, cq_addr)?;
        self.admin_command(ADMIN_CREATE_SQ, 0, cdw10, 1 | (IO_QUEUE_ID << 16), sq_addr)?;
        Ok(())
    }

    fn admin_command(
        &mut self,
        opcode: u8,
        nsid: u32,
        cdw10: u32,
        cdw11: u32,
        data: u64,
    ) -> Result<(), DriverError> {
        let cid = self.admin.next_cid();
        {
            let entry = self.admin.entry();
            write_u8(entry, 0, opcode);
            write_u16(entry, 2, cid);
            write_u32(entry, 4, nsid);
            write_u64(entry, 24, data);
            write_u32(entry, 40, cdw10);
            write_u32(entry, 44, cdw11);
        }
        self.admin.submit();
        if self.admin.wait()? != cid {
            return Err(DriverError::Internal("nvme-cid"));
        }
        Ok(())
    }

    fn submit_io(&mut self, opcode: u8, lba: u64) -> Result<u16, DriverError> {
        if lba >= self.capacity {
            return Err(DriverError::Internal("nvme-range"));
        }
        let data = self.buffer.phys_addr();
        let cid = self.io.next_cid();
        {
            let entry = self.io.entry();
            write_u8(entry, 0, opcode);
            write_u16(entry, 2, cid);
            write_u32(entry, 4, NAMESPACE_ID);
            write_u64(entry, 24, data);
            write_u32(entry, 40, lba as u32);
            write_u32(entry, 44, (lba >> 32) as u32);
            // CDW12: NLB is zero-based, 0 means one block.
            write_u32(entry, 48, 0);
        }
        self.io.submit();
        Ok(cid)
    }

    fn complete_io(&mut self, cid: u16) -> Result<(), DriverError> {
        if self.interrupt_driven && !wait_for_msi(MSI_WAIT_SPINS) {
            crate::kprintln!("[nvme] completion interrupt timed out");
            return Err(DriverError::Timeout);
        }
        if self.io.wait()? != cid {
            return Err(DriverError::Internal("nvme-cid"));
        }
        Ok(())
    }

    /// Prove MSI-X delivery: submit one read and wait for the completion
    /// interrupt before consuming the completion entry. On success the I/O
    /// path switches to interrupt-driven completions.
    pub fn verify_msi(&mut self) -> Result<(), DriverError> {
        // Earlier polled completions also signalled this vector while
        // interrupts were off; deliver and discard that pending notification
        // so the wait below can only be satisfied by the new request.
        crate::arch::interrupts::idle_once();
        MSI_FIRED.store(false, Ordering::SeqCst);
        let cid = self.submit_io(IO_READ, 0)?;
        if !wait_for_msi(MSI_WAIT_SPINS) {
            crate::kprintln!("[nvme] MSI-X completion interrupt timed out");
            return Err(DriverError::Timeout);
        }
        crate::kprintln!("[nvme] MSI-X interrupt delivered");
        if self.io.wait()? != cid {
            return Err(DriverError::Internal("nvme-cid"));
        }
        self.interrupt_driven = true;
        Ok(())
    }

    /// Read back the sector the self-test wrote, now through the
    /// interrupt-driven completion path.
    pub fn verify_interrupt_driven(&mut self) -> Result<(), DriverError> {
        if self.capacity == 0 {
            return Err(DriverError::NoDevice);
        }
        let mut expected = [0u8; SECTOR_SIZE];
        for (index, byte) in expected.iter_mut().enumerate() {
            *byte = (index as u8) ^ 0x3C;
        }
        let mut readback = [0u8; SECTOR_SIZE];
        self.read_sector(self.capacity - 1, &mut readback)?;
        if readback != expected {
            return Err(DriverError::Internal("nvme-irq-readback"));
        }
        Ok(())
    }

    /// Idle for one interrupt: `sti; hlt` accepts the interrupt between them
    /// and the saved flags restore the caller's interrupt state.
    fn idle_once() {
        crate::arch::interrupts::idle_once();
    }

    pub fn read_sector(
        &mut self,
        lba: u64,
        buffer: &mut [u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        let cid = self.submit_io(IO_READ, lba)?;
        self.complete_io(cid)?;
        buffer.copy_from_slice(&self.buffer.as_slice()[..SECTOR_SIZE]);
        Ok(())
    }

    pub fn write_sector(
        &mut self,
        lba: u64,
        buffer: &[u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        if lba >= self.capacity {
            return Err(DriverError::Internal("nvme-range"));
        }
        self.buffer.as_mut_slice()[..SECTOR_SIZE].copy_from_slice(buffer);
        let cid = self.submit_io(IO_WRITE, lba)?;
        self.complete_io(cid)
    }

    /// Prove the data path: write a pattern to the last block, read it back
    /// and check the range guard.
    pub fn selftest(&mut self) -> Result<(), DriverError> {
        if self.capacity == 0 {
            return Err(DriverError::NoDevice);
        }
        let sector = self.capacity - 1;
        let mut pattern = [0u8; SECTOR_SIZE];
        for (index, byte) in pattern.iter_mut().enumerate() {
            *byte = (index as u8) ^ 0x3C;
        }
        self.write_sector(sector, &pattern)?;
        let mut readback = [0u8; SECTOR_SIZE];
        self.read_sector(sector, &mut readback)?;
        if readback != pattern {
            return Err(DriverError::Internal("nvme-readback"));
        }
        let mut data = [0u8; SECTOR_SIZE];
        if self.read_sector(self.capacity, &mut data)
            != Err(DriverError::Internal("nvme-range"))
        {
            return Err(DriverError::Internal("nvme-range-check"));
        }
        Ok(())
    }

    /// Consume one MSI notification without waiting (masking test).
    pub fn take_msi_notification() -> bool {
        MSI_FIRED.swap(false, Ordering::SeqCst)
    }

    /// Read one sector with polling. Used to prove that a masked MSI-X entry
    /// withholds the interrupt while the command still completes.
    pub fn polled_read_sector(
        &mut self,
        lba: u64,
        buffer: &mut [u8; SECTOR_SIZE],
    ) -> Result<(), DriverError> {
        let cid = self.submit_io(IO_READ, lba)?;
        if self.io.wait()? != cid {
            return Err(DriverError::Internal("nvme-cid"));
        }
        buffer.copy_from_slice(&self.buffer.as_slice()[..SECTOR_SIZE]);
        Ok(())
    }

    /// Disable the controller before sleep or removal.
    pub fn quiesce(&self) -> Result<(), DriverError> {
        registers::disable(self.bar0)
    }

    /// Re-enable the controller and recreate the I/O queues on the existing
    /// DMA memory.
    pub fn resume(&mut self) -> Result<(), DriverError> {
        let admin_size = ADMIN_QUEUE_SIZE.min(registers::max_queue_entries(self.bar0));
        let aqa = (admin_size as u32 - 1) | (((admin_size as u32) - 1) << 16);
        registers::enable(self.bar0, aqa, self.admin.sq_phys(), self.admin.cq_phys())?;
        self.admin.rearm();
        self.io.rearm();
        self.identify_namespace()?;
        self.create_io_queues()?;
        // MSI-X stays programmed across the controller reset. Discard any
        // stale notification, then validate the interrupt-driven path with
        // one read.
        crate::arch::interrupts::idle_once();
        MSI_FIRED.store(false, Ordering::SeqCst);
        self.interrupt_driven = true;
        let mut data = [0u8; SECTOR_SIZE];
        self.read_sector(0, &mut data)
    }
}

fn read_u64(data: &[u8], offset: usize) -> u64 {
    let mut value = 0u64;
    for index in 0..8 {
        value |= (data[offset + index] as u64) << (8 * index);
    }
    value
}
