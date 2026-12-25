// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Block I/O contract and request management for storage devices.
//!
//! This module defines the block request lifecycle, queueing, and completion
//! semantics that filesystem and storage drivers operate on.

use core::sync::atomic::{AtomicU64, Ordering};

/// 512-byte sector size for traditional block devices.
pub const SECTOR_SIZE: usize = 512;

/// Maximum number of sectors in a single request (64 KiB).
pub const MAX_SECTORS_PER_REQUEST: u64 = 128;

/// Timeout for block I/O operations in ticks (100 Hz = 10 ms per tick).
pub const DEFAULT_TIMEOUT_TICKS: u64 = 100; // 1 second

/// Unique identifier for a block request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockRequestId(u64);

/// Block I/O operation type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockOp {
    /// Read data from the device.
    Read,
    /// Write data to the device.
    Write,
    /// Flush pending writes to stable storage.
    Flush,
}

/// Status of a completed block request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockStatus {
    /// Request completed successfully.
    Success,
    /// Request timed out.
    Timeout,
    /// Request cancelled.
    Cancelled,
    /// Device error (I/O failure).
    IoError,
    /// Invalid request parameters.
    Invalid,
    /// Device not ready or removed.
    NotReady,
}

/// A block I/O request.
///
/// Requests are issued by the filesystem layer and completed by the
/// device driver. Each request carries ownership of its data buffer.
#[repr(C)]
pub struct BlockRequest {
    /// Unique request ID for tracing and cancellation.
    pub id: BlockRequestId,
    /// Starting LBA (Logical Block Address).
    pub lba: u64,
    /// Number of sectors (512 bytes each).
    pub sectors: u16,
    /// Operation type (Read/Write/Flush).
    pub operation: BlockOp,
    /// Data buffer pointer (owned by the request).
    pub data: *mut u8,
    /// Data length in bytes (must be sectors * 512).
    pub data_len: u16,
    /// Completion callback context (opaque).
    pub context: usize,
}

impl BlockRequest {
    /// Create a new block request.
    pub fn new(
        id: BlockRequestId,
        lba: u64,
        sectors: u16,
        operation: BlockOp,
        data: *mut u8,
        data_len: u16,
    ) -> Self {
        Self {
            id,
            lba,
            sectors,
            operation,
            data,
            data_len,
            context: 0,
        }
    }

    /// Calculate the data pointer offset for a given sector.
    pub fn data_ptr_for_sector(&self, sector_index: u16) -> *mut u8 {
        unsafe { self.data.add((sector_index as usize) * SECTOR_SIZE) }
    }
}

/// Global request ID counter.
static REQUEST_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Allocate a new request ID.
pub fn allocate_request_id() -> BlockRequestId {
    let id = REQUEST_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    BlockRequestId(id)
}

/// Block device operations interface.
///
/// Device drivers implement this trait to provide block I/O services.
pub trait BlockDeviceOps {
    /// Submit a block request. Returns true if the request was accepted.
    fn submit(&self, request: &BlockRequest) -> bool;

    /// Cancel a pending request by ID. Returns true if cancelled.
    fn cancel(&self, id: BlockRequestId) -> bool;

    /// Get the total capacity in sectors.
    fn capacity(&self) -> u64;

    /// Get the maximum transfer size in sectors.
    fn max_transfer_sectors(&self) -> u16 {
        128
    }

    /// Check if the device supports flush operations.
    fn supports_flush(&self) -> bool {
        false
    }
}

/// Block request queue with bounded depth and timeout support.
pub struct BlockQueue {
    /// Maximum queue depth.
    depth: usize,
    /// Current queue length (atomic for lock-free reads).
    len: AtomicU64,
    /// Total requests completed.
    completed: AtomicU64,
    /// Total requests timed out.
    timeouts: AtomicU64,
}

impl BlockQueue {
    /// Create a new block queue with the specified depth.
    pub fn new(depth: usize) -> Self {
        Self {
            depth,
            len: AtomicU64::new(0),
            completed: AtomicU64::new(0),
            timeouts: AtomicU64::new(0),
        }
    }

    /// Check if the queue has room for a new request.
    #[inline]
    pub fn has_room(&self) -> bool {
        self.len.load(Ordering::Relaxed) < self.depth as u64
    }

    /// Increment the queue length (returns true if room was available).
    #[inline]
    pub fn try_enqueue(&self) -> bool {
        let current = self.len.load(Ordering::Relaxed);
        if current >= self.depth as u64 {
            return false;
        }
        self.len
            .compare_exchange(current, current + 1, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }

    /// Decrement the queue length (called on completion).
    #[inline]
    pub fn dequeue(&self) {
        self.len.fetch_sub(1, Ordering::Relaxed);
    }

    /// Record a completed request.
    #[inline]
    pub fn record_completion(&self) {
        self.completed.fetch_add(1, Ordering::Relaxed);
    }

    /// Record a timed out request.
    #[inline]
    pub fn record_timeout(&self) {
        self.timeouts.fetch_add(1, Ordering::Relaxed);
    }

    /// Get current statistics.
    pub fn stats(&self) -> BlockQueueStats {
        BlockQueueStats {
            depth: self.depth,
            len: self.len.load(Ordering::Relaxed),
            completed: self.completed.load(Ordering::Relaxed),
            timeouts: self.timeouts.load(Ordering::Relaxed),
        }
    }
}

/// Block queue statistics.
#[derive(Debug, Clone, Copy)]
pub struct BlockQueueStats {
    /// Maximum queue depth.
    pub depth: usize,
    /// Current queue length.
    pub len: u64,
    /// Total requests completed.
    pub completed: u64,
    /// Total requests timed out.
    pub timeouts: u64,
}