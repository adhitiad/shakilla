// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Integration helpers and self-test entry point for the GPU contract.

use super::{FenceQueue, GpuCommand, GpuError, GpuResourceTable};

/// Validates and applies a GPU command against the resource table and fence queue.
///
/// Resource-side validation runs first, then the command is applied to the
/// resource table and/or fence queue. `Present` and `SignalFence` submit fences
/// after resource-side validation succeeds. Device-loss on either side is surfaced
/// as `DeviceLost` and propagated to both structures.
#[allow(dead_code)] // Used by selftest / wired for TASK-15.
pub(crate) fn submit_command(
    resources: &mut GpuResourceTable,
    fences: &mut FenceQueue,
    cmd: &GpuCommand,
) -> Result<(), GpuError> {
    if resources.is_device_lost() || fences.is_device_lost() {
        resources.mark_device_lost();
        fences.mark_device_lost();
        return Err(GpuError::DeviceLost);
    }
    // Validate resource-side constraints (handles, ranges, sizes, fence id).
    resources.validate_command(cmd)?;
    match *cmd {
        GpuCommand::CreateResource { .. } | GpuCommand::ReleaseResource { .. } => {
            resources.apply(cmd)
        }
        GpuCommand::Submit2D { .. } => Ok(()),
        GpuCommand::Present { fence, .. } => fences.submit(fence),
        GpuCommand::SignalFence { fence } => fences.submit(fence),
    }
}
