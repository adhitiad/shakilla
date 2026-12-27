// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Split virtqueue with the legacy ring layout.
//!
//! Layout inside one contiguous DMA region (all offsets from the region base):
//! descriptor table `16 * size` bytes, available ring at the end of the
//! descriptor table (`flags: u16`, `idx: u16`, `ring: [u16; size]`), then the
//! used ring at the next 4096-byte boundary (`flags: u16`, `idx: u16`,
//! `ring: [{ id: u32, len: u32 }; size]`).
//!
//! Several request chains can be outstanding at once when callers reserve
//! disjoint descriptor ranges with [`VirtQueue::prepare_chain`]. The legacy
//! synchronous path still uses descriptor chain 0.

use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;
use core::sync::atomic::{fence, Ordering};

/// Descriptor continues in the next descriptor.
pub const DESC_F_NEXT: u16 = 1;
/// Descriptor buffer is written by the device.
pub const DESC_F_WRITE: u16 = 2;

/// One descriptor of a request chain.
#[derive(Clone, Copy)]
pub struct Buffer {
    pub addr: u64,
    pub len: u32,
    pub flags: u16,
}

const DESC_SIZE: usize = 16;
const AVAIL_HEADER: usize = 6;
const USED_HEADER: usize = 6;
const USED_ELEM_SIZE: usize = 8;
/// Maximum descriptors in one chain.
const MAX_CHAIN: usize = 8;

/// One split virtqueue backed by exclusive DMA memory.
pub struct VirtQueue {
    rings: DmaBuffer,
    size: u16,
    avail_offset: usize,
    used_offset: usize,
    next_avail: u16,
    last_used: u16,
}

impl VirtQueue {
    /// Allocate rings for a queue of `size` entries (power of two).
    pub fn new(size: u16, max_addr: u64) -> Result<Self, DriverError> {
        if size == 0 || !size.is_power_of_two() {
            return Err(DriverError::Internal("virtqueue-size"));
        }
        let desc_len = DESC_SIZE * size as usize;
        let avail_len = AVAIL_HEADER + 2 * size as usize;
        let used_offset = align_up(desc_len + avail_len, 4096);
        let used_len = USED_HEADER + USED_ELEM_SIZE * size as usize;
        let rings = DmaBuffer::new(used_offset + used_len, max_addr)
            .map_err(|_| DriverError::DmaFailure)?;
        Ok(Self {
            rings,
            size,
            avail_offset: desc_len,
            used_offset,
            next_avail: 0,
            last_used: 0,
        })
    }

    /// Physical address of the queue base (written to the device as a PFN).
    pub fn phys_addr(&self) -> u64 {
        self.rings.phys_addr()
    }

    pub fn size(&self) -> u16 {
        self.size
    }

    pub fn desc_addr(&self) -> u64 {
        self.rings.phys_addr()
    }

    pub fn avail_addr(&self) -> u64 {
        self.rings.phys_addr() + self.avail_offset as u64
    }

    pub fn used_addr(&self) -> u64 {
        self.rings.phys_addr() + self.used_offset as u64
    }

    fn base(&mut self) -> *mut u8 {
        self.rings.as_mut_slice().as_mut_ptr()
    }

    fn write_desc(&mut self, index: u16, buffer: Buffer, next: u16, has_next: bool) {
        let base = self.base();
        let flags = buffer.flags | if has_next { DESC_F_NEXT } else { 0 };
        // SAFETY: `index` is below the queue size, the descriptor table lies
        // inside the DMA region and unaligned writes are allowed.
        unsafe {
            let desc = base.add(index as usize * DESC_SIZE);
            (desc as *mut u64).write_unaligned(buffer.addr);
            (desc.add(8) as *mut u32).write_unaligned(buffer.len);
            (desc.add(12) as *mut u16).write_unaligned(flags);
            (desc.add(14) as *mut u16).write_unaligned(next);
        }
    }

    /// Write a descriptor chain starting at descriptor 0. Returns its head.
    pub fn prepare(&mut self, buffers: &[Buffer]) -> Result<u16, DriverError> {
        self.prepare_chain(0, buffers)
    }

    /// Write a descriptor chain at a fixed descriptor slot.
    ///
    /// This lets several independent request chains stay in flight; the caller
    /// owns non-overlapping ranges and treats `first_desc` as the chain head.
    pub fn prepare_chain(&mut self, first_desc: u16, buffers: &[Buffer]) -> Result<u16, DriverError> {
        if buffers.is_empty() || buffers.len() > MAX_CHAIN {
            return Err(DriverError::Internal("virtqueue-chain"));
        }
        let start = first_desc as usize;
        if start + buffers.len() > self.size as usize {
            return Err(DriverError::Internal("virtqueue-chain"));
        }
        for (index, buffer) in buffers.iter().enumerate() {
            let desc = first_desc + index as u16;
            let has_next = index + 1 < buffers.len();
            self.write_desc(desc, *buffer, desc + 1, has_next);
        }
        Ok(first_desc)
    }

    /// Hand the chain `head` to the device through the available ring.
    pub fn publish(&mut self, head: u16) {
        let slot = (self.next_avail % self.size) as usize;
        let base = self.base();
        // SAFETY: the ring slot lies inside the DMA region; the index field is
        // 2-byte aligned. The fence orders the ring entry before the index
        // update, and the final fence before the caller notifies the device.
        unsafe {
            let ring = base.add(self.avail_offset + 4 + slot * 2) as *mut u16;
            ring.write_unaligned(head);
            fence(Ordering::SeqCst);
            let index = base.add(self.avail_offset + 2) as *mut u16;
            index.write_unaligned(index.read_unaligned().wrapping_add(1));
        }
        fence(Ordering::SeqCst);
        self.next_avail = self.next_avail.wrapping_add(1);
    }

    /// Pop one completion if the device published it, returning the used id.
    pub fn poll_used(&mut self) -> Option<u16> {
        let base = self.base();
        // SAFETY: used ring index is 2-byte aligned inside the DMA region
        // and written by the device, so it is read volatile.
        let index = unsafe { (base.add(self.used_offset + 2) as *const u16).read_volatile() };
        if index == self.last_used {
            return None;
        }
        fence(Ordering::Acquire);
        let slot = (self.last_used % self.size) as usize;
        // SAFETY: used element is 4-byte aligned inside the region.
        let id = unsafe {
            (base.add(self.used_offset + 4 + slot * USED_ELEM_SIZE) as *const u32)
                .read_volatile()
        };
        self.last_used = self.last_used.wrapping_add(1);
        Some(id as u16)
    }

    /// Wait for the device to consume one chain. Returns the used id.
    ///
    /// `spins` bounds the wait: without interrupts enabled during boot, a
    /// counter is the only timeout source. QEMU completes a block request
    /// within a few thousand iterations.
    pub fn wait_used(&mut self, spins: u32) -> Result<u16, DriverError> {
        for _ in 0..spins {
            if let Some(id) = self.poll_used() {
                return Ok(id);
            }
            core::hint::spin_loop();
        }
        Err(DriverError::Timeout)
    }

    /// Reset ring indices after the device was reset. Descriptor contents are
    /// rewritten for every request, so only the index fields must be cleared.
    pub fn rearm(&mut self) {
        let base = self.base();
        // SAFETY: both index fields lie inside the DMA region and are the
        // driver-owned copies the device reads from after a reset.
        unsafe {
            (base.add(self.avail_offset + 2) as *mut u16).write_volatile(0);
            (base.add(self.used_offset + 2) as *mut u16).write_volatile(0);
        }
        self.next_avail = 0;
        self.last_used = 0;
    }
}

fn align_up(value: usize, align: usize) -> usize {
    (value + align - 1) & !(align - 1)
}
