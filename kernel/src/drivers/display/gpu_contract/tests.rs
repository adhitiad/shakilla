// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Deterministic self-tests for the GPU contract (no hardware, no heap).

use super::submit::submit_command;
use super::{
    FenceQueue, FenceState, GpuCommand, GpuError, GpuResourceDesc, GpuResourceKind,
    GpuResourceTable, MAX_GPU_FENCES, MAX_GPU_RESOURCES,
};

fn desc(w: u32, h: u32) -> GpuResourceDesc {
    GpuResourceDesc {
        kind: GpuResourceKind::Buffer2D,
        width: w,
        height: h,
        bytes_per_pixel: 4,
        stride_bytes: w * 4,
    }
}

fn fail(reason: &'static str) -> bool {
    crate::kprintln!("GRAPHICS_GPU_CONTRACT_FAIL {}", reason);
    false
}

pub(crate) fn run() -> bool {
    valid_path()
        && invalid_handle()
        && invalid_offset_size()
        && out_of_slots()
        && device_lost_fallback()
}

fn valid_path() -> bool {
    let mut resources = GpuResourceTable::new();
    let mut fences = FenceQueue::new();
    let create = GpuCommand::CreateResource { id: 1, desc: desc(2, 2) };
    if submit_command(&mut resources, &mut fences, &create).is_err() {
        return fail("create");
    }
    let copy = GpuCommand::Submit2D {
        src: 1,
        dst: 1,
        src_offset: 0,
        dst_offset: 0,
        len: 16,
    };
    if submit_command(&mut resources, &mut fences, &copy).is_err() {
        return fail("submit2d");
    }
    let present = GpuCommand::Present { resource: 1, fence: 10 };
    if submit_command(&mut resources, &mut fences, &present).is_err() {
        return fail("present");
    }
    if fences.state(10) != Ok(FenceState::Submitted) {
        return fail("present-fence-state");
    }
    if fences.complete(10).is_err() {
        return fail("fence-complete");
    }
    if fences.state(10) != Ok(FenceState::Completed) {
        return fail("fence-completed-state");
    }
    if fences.release(10).is_err() {
        return fail("fence-release");
    }
    let signal = GpuCommand::SignalFence { fence: 11 };
    if submit_command(&mut resources, &mut fences, &signal).is_err() {
        return fail("signal");
    }
    if fences.complete(11).is_err() || fences.release(11).is_err() {
        return fail("signal-complete");
    }
    let release = GpuCommand::ReleaseResource { id: 1 };
    if submit_command(&mut resources, &mut fences, &release).is_err() {
        return fail("release");
    }
    true
}

fn invalid_handle() -> bool {
    let mut resources = GpuResourceTable::new();
    let mut fences = FenceQueue::new();
    let bad_create = GpuCommand::CreateResource { id: 0, desc: desc(1, 1) };
    if submit_command(&mut resources, &mut fences, &bad_create) != Err(GpuError::InvalidHandle) {
        return fail("zero-handle");
    }
    let bad_release = GpuCommand::ReleaseResource { id: 99 };
    if submit_command(&mut resources, &mut fences, &bad_release) != Err(GpuError::InvalidHandle) {
        return fail("unknown-handle");
    }
    let bad_present = GpuCommand::Present { resource: 99, fence: 1 };
    if submit_command(&mut resources, &mut fences, &bad_present) != Err(GpuError::InvalidHandle) {
        return fail("present-unknown");
    }
    let bad_signal = GpuCommand::SignalFence { fence: 0 };
    if submit_command(&mut resources, &mut fences, &bad_signal) != Err(GpuError::InvalidHandle) {
        return fail("signal-zero");
    }
    true
}

fn invalid_offset_size() -> bool {
    let mut resources = GpuResourceTable::new();
    let mut fences = FenceQueue::new();
    let bad_desc = GpuCommand::CreateResource {
        id: 1,
        desc: GpuResourceDesc {
            kind: GpuResourceKind::Buffer2D,
            width: 0,
            height: 1,
            bytes_per_pixel: 4,
            stride_bytes: 4,
        },
    };
    if submit_command(&mut resources, &mut fences, &bad_desc) != Err(GpuError::InvalidSize) {
        return fail("bad-size");
    }
    let ok = GpuCommand::CreateResource { id: 1, desc: desc(2, 2) }; // 16 bytes
    if submit_command(&mut resources, &mut fences, &ok).is_err() {
        return fail("setup-size");
    }
    let bad_len = GpuCommand::Submit2D {
        src: 1,
        dst: 1,
        src_offset: 0,
        dst_offset: 0,
        len: 0,
    };
    if submit_command(&mut resources, &mut fences, &bad_len) != Err(GpuError::InvalidSize) {
        return fail("zero-len");
    }
    let bad_offset = GpuCommand::Submit2D {
        src: 1,
        dst: 1,
        src_offset: 12,
        dst_offset: 0,
        len: 8,
    };
    if submit_command(&mut resources, &mut fences, &bad_offset) != Err(GpuError::InvalidOffset) {
        return fail("bad-offset");
    }
    true
}

fn out_of_slots() -> bool {
    let mut resources = GpuResourceTable::new();
    let mut fences = FenceQueue::new();
    let mut id: u32 = 1;
    while (id as usize) <= MAX_GPU_RESOURCES {
        let cmd = GpuCommand::CreateResource { id, desc: desc(1, 1) };
        if submit_command(&mut resources, &mut fences, &cmd).is_err() {
            return fail("fill-resources");
        }
        id += 1;
    }
    let extra = GpuCommand::CreateResource { id: 999, desc: desc(1, 1) };
    if submit_command(&mut resources, &mut fences, &extra) != Err(GpuError::OutOfSlots) {
        return fail("resource-slots");
    }
    let mut f: u64 = 1;
    while (f as usize) <= MAX_GPU_FENCES {
        if fences.submit(f).is_err() {
            return fail("fill-fences");
        }
        f += 1;
    }
    if fences.submit(999) != Err(GpuError::OutOfSlots) {
        return fail("fence-slots");
    }
    true
}

fn device_lost_fallback() -> bool {
    let mut resources = GpuResourceTable::new();
    let mut fences = FenceQueue::new();
    let create = GpuCommand::CreateResource { id: 1, desc: desc(1, 1) };
    if submit_command(&mut resources, &mut fences, &create).is_err() {
        return fail("lost-setup");
    }
    resources.mark_device_lost();
    fences.mark_device_lost();
    let after_create = GpuCommand::CreateResource { id: 2, desc: desc(1, 1) };
    if submit_command(&mut resources, &mut fences, &after_create) != Err(GpuError::DeviceLost) {
        return fail("lost-create");
    }
    let after_present = GpuCommand::Present { resource: 1, fence: 1 };
    if submit_command(&mut resources, &mut fences, &after_present) != Err(GpuError::DeviceLost) {
        return fail("lost-present");
    }
    let after_signal = GpuCommand::SignalFence { fence: 2 };
    if submit_command(&mut resources, &mut fences, &after_signal) != Err(GpuError::DeviceLost) {
        return fail("lost-signal");
    }
    if fences.complete(1) != Err(GpuError::DeviceLost) {
        return fail("lost-complete");
    }
    true
}