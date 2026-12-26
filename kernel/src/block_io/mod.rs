// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Block I/O contract for storage devices.
//!
//! This module defines the request lifecycle, bounded queueing, completion,
//! timeout and cancellation semantics that filesystem and storage drivers
//! operate on. The active FAT volume path still uses `drivers::block`; this
//! contract is additive and is exercised by the mock boot self-test and the
//! virtio-blk benchmark/path.
//!
//! # Request lifecycle
//!
//! 1. The caller allocates a request ID with [`allocate_request_id`] and
//!    submits a [`BlockRequest`] to a [`BlockQueue`].
//! 2. The queue validates the request against the device capacity, maximum
//!    transfer size and flush capability, stores a copy in its bounded ring
//!    and calls [`BlockDeviceOps::submit`].
//! 3. A device may complete synchronously by returning
//!    [`BlockSubmit::Completed`] (the safe synchronous fallback), or accept the
//!    request as pending and report it later through
//!    [`BlockDeviceOps::poll_completion`].
//! 4. The caller drains terminal results with [`BlockQueue::poll_completion`].
//!    A completed but undrained entry still occupies a queue slot, so a full
//!    completion ring can never lose a completion.
//!
//! # Buffer ownership
//!
//! A request's `data` buffer is owned by the caller and must remain valid
//! until a terminal completion is returned by the queue. The device must not
//! access (read, write, or DMA-map) the buffer after a terminal completion or
//! after `cancel`/`reset` reports success. Read and write requests carry
//! `sectors * 512` bytes and must not wrap the device capacity; flush requests
//! carry no buffer (`sectors == 0`, `data_len == 0`).
//!
//! The queue does not require a particular pointer alignment, but a driver
//! that hands a buffer to DMA must copy or pin it in device-accessible memory
//! according to its own transport constraints. x86_64 DMA is cache-coherent
//! for the transports used here; non-coherent devices are responsible for
//! their own cache maintenance.
//!
//! # Cross-device DMA/ownership contract
//!
//! - One `BlockQueue` is bound to one device instance. A request submitted to
//!   a queue must target that device only; never share one in-flight request
//!   buffer across devices/queues.
//! - DMA buffers allocated by a driver (descriptor rings, PRDT/command tables,
//!   bounce pages) are owned by that driver/device instance and may be reused
//!   only after the device proves the transfer completed or was quiesced by a
//!   successful reset.
//! - Cross-device merge/reorder is forbidden unless a future layer proves
//!   ordering, completion identity, and error attribution per device. Current
//!   virtio-blk/AHCI/NVMe paths are independent.
//! - The caller must not free/reuse `data` on `submit` acceptance; it must
//!   wait for queue completion. On reset failure the buffer is still unsafe
//!   because the device may still DMA.
//! - Validation status: contract only for cross-device cases. Real multi-device
//!   DMA validation is **not** done (no QEMU/physical evidence).
//!
//! # Ordering, timeout and reset
//!
//! Pending requests are submitted in order, but a device may complete them out
//! of order; completions are returned in the order the device reported them.
//! Each pending request has a deadline in 100 Hz timer ticks. On deadline the
//! queue asks the device to cancel; if that is refused it asks the device to
//! reset. A successful reset makes every in-flight buffer safe again, so the
//! timed-out request completes with [`BlockStatus::Timeout`] and other aborted
//! requests complete with [`BlockStatus::NotReady`]. If neither cancel nor
//! reset succeeds the entry stays pending because freeing it would risk DMA
//! into a caller buffer that is still in use.
//!
//! Device removal: the queue surfaces removal as `NotReady` rejection or as
//! reset-failure safety (pending requests stay pending rather than freeing
//! buffers that a device may still DMA into). No QEMU hot-unplug path is
//! exercised; cache/VFS integration remains separate TASK-18 work.

mod queue;
pub mod selftest;

use core::sync::atomic::{AtomicU64, Ordering};

pub use queue::{BlockCompletion, BlockQueue, BlockQueueStats, BlockSubmitError};

/// 512-byte sector size for traditional block devices.
pub const SECTOR_SIZE: usize = 512;

/// Maximum number of sectors in a single request (64 KiB).
pub const MAX_SECTORS_PER_REQUEST: u16 = 128;

/// Maximum queue depth accepted by [`BlockQueue::new`].
pub const MAX_QUEUE_DEPTH: usize = 16;

/// Default request timeout in 100 Hz timer ticks (1 second).
pub const DEFAULT_TIMEOUT_TICKS: u64 = 100;

/// Unique identifier for a block request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockRequestId(u64);

impl BlockRequestId {
    /// Raw numeric value for tracing and deterministic tests.
    pub const fn value(self) -> u64 {
        self.0
    }
}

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
    /// Request cancelled before completion.
    Cancelled,
    /// Device error (I/O failure).
    IoError,
    /// Invalid request parameters.
    Invalid,
    /// Device not ready or removed.
    NotReady,
    /// Device queue has no free slot.
    Busy,
}

/// Request constructor and timeout configuration.
impl BlockRequest {
    /// Create a new block request with the default timeout.
    ///
    /// `data_len` is a `u32` so a full 128-sector (64 KiB) request can be
    /// represented without truncation. The request is validated when it is
    /// submitted to a [`BlockQueue`].
    pub fn new(
        id: BlockRequestId,
        lba: u64,
        sectors: u16,
        operation: BlockOp,
        data: *mut u8,
        data_len: u32,
    ) -> Self {
        Self {
            id,
            lba,
            sectors,
            operation,
            data,
            data_len,
            context: 0,
            timeout_ticks: DEFAULT_TIMEOUT_TICKS,
        }
    }

    /// Set the per-request timeout in 100 Hz timer ticks.
    ///
    /// Zero is rejected at submission time.
    pub fn with_timeout_ticks(mut self, ticks: u64) -> Self {
        self.timeout_ticks = ticks;
        self
    }

    /// Set the opaque completion context returned with the result.
    pub fn with_context(mut self, context: usize) -> Self {
        self.context = context;
        self
    }

    /// Calculate the data pointer offset for a given sector.
    pub fn data_ptr_for_sector(&self, sector_index: u16) -> *mut u8 {
        // SAFETY: the caller guarantees the request buffer covers at least
        // `sectors * SECTOR_SIZE` bytes and `sector_index < sectors` is
        // enforced by the caller's request construction.
        unsafe { self.data.add((sector_index as usize) * SECTOR_SIZE) }
    }
}

/// A block I/O request.
///
/// Requests are copied into the queue ring; `data` remains a borrowed pointer
/// to caller-owned storage until completion.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BlockRequest {
    /// Unique request ID for tracing and cancellation.
    pub id: BlockRequestId,
    /// Starting LBA (Logical Block Address).
    pub lba: u64,
    /// Number of sectors (512 bytes each); zero for flush.
    pub sectors: u16,
    /// Operation type (Read/Write/Flush).
    pub operation: BlockOp,
    /// Data buffer pointer (owned by the caller).
    pub data: *mut u8,
    /// Data length in bytes (must be `sectors * 512`; zero for flush).
    pub data_len: u32,
    /// Completion callback context (opaque).
    pub context: usize,
    /// Timeout in 100 Hz timer ticks; must be non-zero.
    pub timeout_ticks: u64,
}

/// Global request ID counter. IDs are never reused in one boot.
static REQUEST_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Allocate a new request ID. ID 0 is reserved as the empty sentinel.
pub fn allocate_request_id() -> BlockRequestId {
    let id = REQUEST_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    BlockRequestId(id)
}

/// Immediate result of [`BlockDeviceOps::submit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockSubmit {
    /// The device completed synchronously with this status.
    Completed(BlockStatus),
    /// The device accepted the request and will report it through
    /// [`BlockDeviceOps::poll_completion`].
    Pending,
    /// The device refused the request with this status.
    Rejected(BlockStatus),
}

/// Block device operations interface.
///
/// Device drivers implement this trait to provide block I/O services. A
/// synchronous-only driver returns [`BlockSubmit::Completed`] from `submit`;
/// an asynchronous driver returns [`BlockSubmit::Pending`] and reports terminal
/// results through `poll_completion`.
pub trait BlockDeviceOps {
    /// Submit a block request.
    fn submit(&self, request: &BlockRequest) -> BlockSubmit;

    /// Poll one terminal completion, or `None` when nothing finished.
    fn poll_completion(&self) -> Option<BlockCompletion> {
        None
    }

    /// Cancel a pending request by ID.
    ///
    /// Returns `true` only when the device guarantees that the request's data
    /// buffer is no longer referenced and no later completion will arrive.
    fn cancel(&self, _id: BlockRequestId) -> bool {
        false
    }

    /// Quiesce the device and discard every in-flight request.
    ///
    /// Returns `true` only when every request buffer is safe to reuse and the
    /// device is ready for new submissions. The queue turns this into
    /// `NotReady` completions for the affected requests.
    fn reset(&self) -> bool {
        false
    }

    /// Total device capacity in sectors.
    fn capacity(&self) -> u64;

    /// Maximum transfer size in sectors.
    fn max_transfer_sectors(&self) -> u16 {
        MAX_SECTORS_PER_REQUEST
    }

    /// Whether the device supports flush requests.
    fn supports_flush(&self) -> bool {
        false
    }
}
