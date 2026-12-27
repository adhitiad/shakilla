// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Bounded GPU command/resource/fence contract (software-only, prep for TASK-15).
//!
//! This module defines validated types and fixed-capacity tables for GPU resource
//! and fence management. It performs no hardware access and no heap allocation.
//! Real virtio-gpu transport can plug into this contract later.

/// Opaque GPU resource handle.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
pub type ResourceId = u32;
/// Monotonic fence identifier.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
pub type FenceId = u64;

/// Maximum number of live GPU resources tracked by the contract.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
pub const MAX_GPU_RESOURCES: usize = 16;
/// Maximum number of fence slots tracked at once.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
pub const MAX_GPU_FENCES: usize = 32;
/// Hard cap for a single resource allocation (bytes).
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
pub const MAX_GPU_RESOURCE_BYTES: usize = 64 * 1024 * 1024;

/// Errors returned by GPU contract validation and table operations.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GpuError {
    /// Handle is zero, unknown, or already released.
    InvalidHandle,
    /// Size, dimensions, or stride are invalid.
    InvalidSize,
    /// Offset/length range is out of bounds.
    InvalidOffset,
    /// Device is lost; caller must fall back to software path.
    DeviceLost,
    /// Operation or kind is not supported by this contract.
    Unsupported,
    /// Fixed-capacity table/fence queue has no free slot.
    OutOfSlots,
}

/// Kind of GPU resource.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GpuResourceKind {
    /// 2D pixel buffer.
    Buffer2D,
}

/// Resource geometry/format description.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GpuResourceDesc {
    pub kind: GpuResourceKind,
    pub width: u32,
    pub height: u32,
    pub bytes_per_pixel: u32,
    pub stride_bytes: u32,
}

#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
impl GpuResourceDesc {
    /// Validates dimensions and computes total byte length.
    pub fn validated_byte_len(&self) -> Result<usize, GpuError> {
        match self.kind {
            GpuResourceKind::Buffer2D => {}
        }
        if self.width == 0 || self.height == 0 || self.bytes_per_pixel == 0 {
            return Err(GpuError::InvalidSize);
        }
        if self.bytes_per_pixel > 4 {
            return Err(GpuError::Unsupported);
        }
        let row_bytes = (self.width as usize)
            .checked_mul(self.bytes_per_pixel as usize)
            .ok_or(GpuError::InvalidSize)?;
        let stride = self.stride_bytes as usize;
        if stride < row_bytes {
            return Err(GpuError::InvalidSize);
        }
        let total = (self.height as usize)
            .checked_mul(stride)
            .ok_or(GpuError::InvalidSize)?;
        if total == 0 || total > MAX_GPU_RESOURCE_BYTES {
            return Err(GpuError::InvalidSize);
        }
        Ok(total)
    }
}

/// A live GPU resource record.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GpuResource {
    pub id: ResourceId,
    pub desc: GpuResourceDesc,
    pub byte_len: usize,
}

/// Bounded command set accepted by the contract.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GpuCommand {
    /// Create a resource with a caller-chosen id.
    CreateResource {
        id: ResourceId,
        desc: GpuResourceDesc,
    },
    /// Release a resource by id.
    ReleaseResource { id: ResourceId },
    /// Validate a 2D metadata-only blit/copy range (no hardware transfer).
    Submit2D {
        src: ResourceId,
        dst: ResourceId,
        src_offset: usize,
        dst_offset: usize,
        len: usize,
    },
    /// Mark a present request for a resource and associate a fence.
    Present { resource: ResourceId, fence: FenceId },
    /// Signal/submit a fence marker.
    SignalFence { fence: FenceId },
}

/// Fixed-capacity resource table with device-loss state.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, Debug)]
pub struct GpuResourceTable {
    slots: [Option<GpuResource>; MAX_GPU_RESOURCES],
    device_lost: bool,
}

#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
impl GpuResourceTable {
    /// Creates an empty table.
    pub const fn new() -> Self {
        Self {
            slots: [None; MAX_GPU_RESOURCES],
            device_lost: false,
        }
    }

    /// Marks the device as lost; subsequent mutating operations fail explicitly.
    pub fn mark_device_lost(&mut self) {
        self.device_lost = true;
    }

    /// Returns whether the device has been marked lost.
    pub fn is_device_lost(&self) -> bool {
        self.device_lost
    }

    /// Clears device-lost state (used only for explicit recovery/testing paths).
    pub fn clear_device_lost(&mut self) {
        self.device_lost = false;
    }

    /// Looks up a resource by id.
    pub fn get(&self, id: ResourceId) -> Result<GpuResource, GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let mut i = 0;
        while i < self.slots.len() {
            if let Some(resource) = self.slots[i] {
                if resource.id == id {
                    return Ok(resource);
                }
            }
            i += 1;
        }
        Err(GpuError::InvalidHandle)
    }

    /// Creates a resource in a free slot after validating the descriptor.
    pub fn create(&mut self, id: ResourceId, desc: GpuResourceDesc) -> Result<(), GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let byte_len = desc.validated_byte_len()?;
        let mut free: Option<usize> = None;
        let mut i = 0;
        while i < self.slots.len() {
            match self.slots[i] {
                Some(existing) if existing.id == id => return Err(GpuError::InvalidHandle),
                None if free.is_none() => free = Some(i),
                _ => {}
            }
            i += 1;
        }
        let slot = free.ok_or(GpuError::OutOfSlots)?;
        self.slots[slot] = Some(GpuResource { id, desc, byte_len });
        Ok(())
    }

    /// Releases a resource by id.
    pub fn release(&mut self, id: ResourceId) -> Result<(), GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let mut i = 0;
        while i < self.slots.len() {
            if let Some(resource) = self.slots[i] {
                if resource.id == id {
                    self.slots[i] = None;
                    return Ok(());
                }
            }
            i += 1;
        }
        Err(GpuError::InvalidHandle)
    }

    /// Validates a command against current table state.
    pub fn validate_command(&self, cmd: &GpuCommand) -> Result<(), GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        match *cmd {
            GpuCommand::CreateResource { id, desc } => {
                if id == 0 {
                    return Err(GpuError::InvalidHandle);
                }
                let _ = desc.validated_byte_len()?;
                if self.contains(id) {
                    return Err(GpuError::InvalidHandle);
                }
                if !self.has_free_slot() {
                    return Err(GpuError::OutOfSlots);
                }
                Ok(())
            }
            GpuCommand::ReleaseResource { id } => {
                let _ = self.get(id)?;
                Ok(())
            }
            GpuCommand::Submit2D {
                src,
                dst,
                src_offset,
                dst_offset,
                len,
            } => {
                if len == 0 {
                    return Err(GpuError::InvalidSize);
                }
                let src_res = self.get(src)?;
                let dst_res = self.get(dst)?;
                validate_range(src_res.byte_len, src_offset, len)?;
                validate_range(dst_res.byte_len, dst_offset, len)?;
                Ok(())
            }
            GpuCommand::Present { resource, fence } => {
                let _ = self.get(resource)?;
                if fence == 0 {
                    return Err(GpuError::InvalidHandle);
                }
                Ok(())
            }
            GpuCommand::SignalFence { fence } => {
                if fence == 0 {
                    return Err(GpuError::InvalidHandle);
                }
                Ok(())
            }
        }
    }

    /// Applies a validated command to the table state.
    pub fn apply(&mut self, cmd: &GpuCommand) -> Result<(), GpuError> {
        self.validate_command(cmd)?;
        match *cmd {
            GpuCommand::CreateResource { id, desc } => self.create(id, desc),
            GpuCommand::ReleaseResource { id } => self.release(id),
            GpuCommand::Submit2D { .. }
            | GpuCommand::Present { .. }
            | GpuCommand::SignalFence { .. } => Ok(()),
        }
    }

    fn contains(&self, id: ResourceId) -> bool {
        let mut i = 0;
        while i < self.slots.len() {
            if let Some(resource) = self.slots[i] {
                if resource.id == id {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn has_free_slot(&self) -> bool {
        let mut i = 0;
        while i < self.slots.len() {
            if self.slots[i].is_none() {
                return true;
            }
            i += 1;
        }
        false
    }
}

impl Default for GpuResourceTable {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
fn validate_range(total: usize, offset: usize, len: usize) -> Result<(), GpuError> {
    let end = offset.checked_add(len).ok_or(GpuError::InvalidOffset)?;
    if end > total {
        return Err(GpuError::InvalidOffset);
    }
    Ok(())
}

/// Fence lifecycle state.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FenceState {
    Submitted,
    Completed,
}

/// One fence queue entry.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FenceEntry {
    pub id: FenceId,
    pub state: FenceState,
}

/// Fixed-capacity fence queue.
#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
#[derive(Clone, Copy, Debug)]
pub struct FenceQueue {
    slots: [Option<FenceEntry>; MAX_GPU_FENCES],
    device_lost: bool,
}

#[allow(dead_code)] // Wired by Task 2 (gpu_contract selftest) / TASK-15.
impl FenceQueue {
    /// Creates an empty fence queue.
    pub const fn new() -> Self {
        Self {
            slots: [None; MAX_GPU_FENCES],
            device_lost: false,
        }
    }

    /// Marks the device as lost.
    pub fn mark_device_lost(&mut self) {
        self.device_lost = true;
    }

    /// Returns whether the queue is in device-lost state.
    pub fn is_device_lost(&self) -> bool {
        self.device_lost
    }

    /// Clears device-lost state (explicit recovery/testing path).
    pub fn clear_device_lost(&mut self) {
        self.device_lost = false;
    }

    /// Submits a fence id as pending.
    pub fn submit(&mut self, id: FenceId) -> Result<(), GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let mut free: Option<usize> = None;
        let mut i = 0;
        while i < self.slots.len() {
            match self.slots[i] {
                Some(entry) if entry.id == id => return Err(GpuError::InvalidHandle),
                None if free.is_none() => free = Some(i),
                _ => {}
            }
            i += 1;
        }
        let slot = free.ok_or(GpuError::OutOfSlots)?;
        self.slots[slot] = Some(FenceEntry {
            id,
            state: FenceState::Submitted,
        });
        Ok(())
    }

    /// Marks a submitted fence as completed.
    pub fn complete(&mut self, id: FenceId) -> Result<(), GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let mut i = 0;
        while i < self.slots.len() {
            if let Some(entry) = self.slots[i] {
                if entry.id == id {
                    self.slots[i] = Some(FenceEntry {
                        id,
                        state: FenceState::Completed,
                    });
                    return Ok(());
                }
            }
            i += 1;
        }
        Err(GpuError::InvalidHandle)
    }

    /// Returns fence state for an id.
    pub fn state(&self, id: FenceId) -> Result<FenceState, GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let mut i = 0;
        while i < self.slots.len() {
            if let Some(entry) = self.slots[i] {
                if entry.id == id {
                    return Ok(entry.state);
                }
            }
            i += 1;
        }
        Err(GpuError::InvalidHandle)
    }

    /// Removes a completed fence from tracking.
    pub fn release(&mut self, id: FenceId) -> Result<(), GpuError> {
        if self.device_lost {
            return Err(GpuError::DeviceLost);
        }
        if id == 0 {
            return Err(GpuError::InvalidHandle);
        }
        let mut i = 0;
        while i < self.slots.len() {
            if let Some(entry) = self.slots[i] {
                if entry.id == id {
                    if entry.state != FenceState::Completed {
                        return Err(GpuError::Unsupported);
                    }
                    self.slots[i] = None;
                    return Ok(());
                }
            }
            i += 1;
        }
        Err(GpuError::InvalidHandle)
    }
}

impl Default for FenceQueue {
    fn default() -> Self {
        Self::new()
    }
}

mod submit;
#[cfg_attr(not(test), allow(dead_code))]
mod tests;

#[allow(unused_imports)]
pub(super) use submit::submit_command;
pub(super) use tests::run as run_selftest;
