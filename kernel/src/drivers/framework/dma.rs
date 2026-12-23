// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! DMA buffer ownership.
//!
//! A `DmaBuffer` is physically contiguous, zeroed memory below a device's
//! address limit. It owns its frames exclusively until dropped: no other
//! allocator path can hand the same physical range to another owner.
//!
//! Cache coherency: x86_64 DMA is coherent with respect to CPU caches for the
//! devices this kernel drives (PCI bus-mastering DMA snoops the caches), so no
//! explicit flush is required. Devices with non-coherent DMA would need a
//! per-architecture flush hook before this contract can cover them.

use crate::memory::frame::{free_frame, phys_to_virt, reserve_contiguous_below, PAGE_SIZE};

/// DMA allocation failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DmaError {
    /// A zero-length buffer is not a valid DMA allocation.
    Empty,
    /// No contiguous physical run below the device's address limit.
    OutOfMemory,
}

/// Exclusive, physically contiguous DMA buffer.
pub struct DmaBuffer {
    phys: u64,
    len: usize,
    frames: usize,
}

impl DmaBuffer {
    /// Allocate `len` bytes (rounded up to pages) whose physical range lies
    /// entirely below `max_addr` (for example `0x1_0000_0000` for a 32-bit
    /// bus-mastering device).
    pub fn new(len: usize, max_addr: u64) -> Result<Self, DmaError> {
        if len == 0 {
            return Err(DmaError::Empty);
        }
        let page = PAGE_SIZE as usize;
        let frames = len.div_ceil(page);
        let phys = reserve_contiguous_below(frames, max_addr).ok_or(DmaError::OutOfMemory)?;
        // SAFETY: the frames were just reserved for this buffer and the direct
        // physical map is active; nothing else references this range.
        unsafe {
            core::ptr::write_bytes(phys_to_virt(phys) as *mut u8, 0, frames * page);
        }
        Ok(Self { phys, len, frames })
    }

    /// Physical address the device programs into its DMA registers.
    pub fn phys_addr(&self) -> u64 {
        self.phys
    }

    /// Requested length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Always false: a zero-length buffer is rejected by [`DmaBuffer::new`].
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// CPU view of the buffer.
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: the frames are owned by this buffer until drop and the
        // direct map gives a valid virtual alias for the whole length.
        unsafe { core::slice::from_raw_parts(phys_to_virt(self.phys) as *const u8, self.len) }
    }

    /// Mutable CPU view of the buffer.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: as `as_slice`, with exclusive access through `&mut self`.
        unsafe { core::slice::from_raw_parts_mut(phys_to_virt(self.phys) as *mut u8, self.len) }
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        for page in 0..self.frames {
            let pa = self.phys + (page as u64) * PAGE_SIZE;
            // SAFETY: each frame was reserved by `new` and is no longer mapped
            // or referenced once the buffer is dropped.
            let _ = unsafe { free_frame(pa) };
        }
    }
}
