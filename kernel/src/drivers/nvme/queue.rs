// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! NVMe submission/completion queue pair.
//!
//! One queue pair owns its SQ and CQ DMA pages, tracks the SQ tail and CQ
//! head, and implements the phase-bit completion protocol. Commands are
//! polled to completion; the controller doorbells are written through the
//! MMIO window.

use super::registers;
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;
use core::sync::atomic::{fence, Ordering};

pub const SQE_BYTES: usize = 64;
pub const CQE_BYTES: usize = 16;
/// Approximate completion timeout in spin iterations; interrupts are off
/// during boot, so a counter is the only timeout source.
const WAIT_SPINS: u32 = 20_000_000;

/// Write a field into a command entry.
pub fn write_u8(entry: &mut [u8], offset: usize, value: u8) {
    entry[offset] = value;
}

pub fn write_u16(entry: &mut [u8], offset: usize, value: u16) {
    entry[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn write_u32(entry: &mut [u8], offset: usize, value: u32) {
    entry[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn write_u64(entry: &mut [u8], offset: usize, value: u64) {
    entry[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

/// One NVMe queue pair (submission + completion).
pub struct QueuePair {
    sq: DmaBuffer,
    cq: DmaBuffer,
    size: u16,
    sq_tail: u16,
    cq_head: u16,
    phase: bool,
    bar0: u64,
    sq_doorbell: u64,
    cq_doorbell: u64,
    next_cid: u16,
}

impl QueuePair {
    /// Allocate both rings for queue `qid` with `size` entries.
    pub fn new(
        bar0: u64,
        qid: u16,
        size: u16,
        max_addr: u64,
    ) -> Result<Self, DriverError> {
        if size == 0 || !size.is_power_of_two() {
            return Err(DriverError::Internal("nvme-queue-size"));
        }
        let sq = DmaBuffer::new(SQE_BYTES * size as usize, max_addr)
            .map_err(|_| DriverError::DmaFailure)?;
        let cq = DmaBuffer::new(CQE_BYTES * size as usize, max_addr)
            .map_err(|_| DriverError::DmaFailure)?;
        Ok(Self {
            sq,
            cq,
            size,
            sq_tail: 0,
            cq_head: 0,
            // The controller sets phase 1 on the first completion after reset.
            phase: true,
            bar0,
            sq_doorbell: registers::sq_doorbell(bar0, qid),
            cq_doorbell: registers::cq_doorbell(bar0, qid),
            next_cid: 0,
        })
    }

    pub fn sq_phys(&self) -> u64 {
        self.sq.phys_addr()
    }

    pub fn cq_phys(&self) -> u64 {
        self.cq.phys_addr()
    }

    /// Allocate the command identifier for the next command.
    pub fn next_cid(&mut self) -> u16 {
        let cid = self.next_cid;
        self.next_cid = self.next_cid.wrapping_add(1);
        cid
    }

    /// Mutable view of the next submission entry (at the current tail).
    pub fn entry(&mut self) -> &mut [u8] {
        let start = self.sq_tail as usize * SQE_BYTES;
        &mut self.sq.as_mut_slice()[start..start + SQE_BYTES]
    }

    /// Reset queue progress after a controller reset. The completion ring is
    /// cleared so stale entries cannot satisfy the phase protocol.
    pub fn rearm(&mut self) {
        self.cq.as_mut_slice().fill(0);
        self.sq_tail = 0;
        self.cq_head = 0;
        self.phase = true;
        self.next_cid = 0;
    }

    /// Publish the entry at the tail and ring the submission doorbell.
    pub fn submit(&mut self) {        self.sq_tail = (self.sq_tail + 1) % self.size;
        fence(Ordering::SeqCst);
        // SAFETY: the doorbell register lies inside the controller BAR.
        unsafe {
            core::ptr::write_volatile(
                (crate::memory::frame::phys_to_virt(self.bar0 + self.sq_doorbell)) as *mut u32,
                self.sq_tail as u32,
            );
        }
    }

    /// Wait for one completion. Returns the command identifier.
    pub fn wait(&mut self) -> Result<u16, DriverError> {
        for _ in 0..WAIT_SPINS {
            let slot = self.cq_head as usize * CQE_BYTES;
            let entry = &self.cq.as_slice()[slot..slot + CQE_BYTES];
            let status = u16::from_le_bytes([entry[14], entry[15]]);
            if (status & 1) == self.phase as u16 {
                fence(Ordering::Acquire);
                let cid = u16::from_le_bytes([entry[12], entry[13]]);
                let code = status >> 1;
                self.cq_head = (self.cq_head + 1) % self.size;
                if self.cq_head == 0 {
                    self.phase = !self.phase;
                }
                // SAFETY: as `submit`.
                unsafe {
                    core::ptr::write_volatile(
                        (crate::memory::frame::phys_to_virt(self.bar0 + self.cq_doorbell))
                            as *mut u32,
                        self.cq_head as u32,
                    );
                }
                if code != 0 {
                    crate::kprintln!(
                        "[nvme] command failed: cid={} status={:#06x}",
                        cid,
                        status
                    );
                    return Err(DriverError::Internal("nvme-status"));
                }
                return Ok(cid);
            }
            core::hint::spin_loop();
        }
        let entry = &self.cq.as_slice()[..CQE_BYTES];
        crate::kprintln!(
            "[nvme] timeout: head={} phase={} cqe_cid={} cqe_status={:#06x}",
            self.cq_head,
            self.phase,
            u16::from_le_bytes([entry[12], entry[13]]),
            u16::from_le_bytes([entry[14], entry[15]])
        );
        Err(DriverError::Timeout)
    }
}
