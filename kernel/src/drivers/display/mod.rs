// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Display driver family: the framebuffer/GPU contract and the boot
//! framebuffer implementation.
//!
//! Contract: `contract.rs` (surface geometry, pixel formats, bounds-checked
//! drawing, `DisplayDevice`). Implementation: `bootfb.rs`. A GPU command
//! transport (virtio-gpu or a physical target) plugs into the same contract;
//! TASK-19 owns the composition layer above it.

pub mod bootfb;
pub mod contract;

use crate::drivers::framework::device::{Device, Resource};
use crate::drivers::framework::registry;

/// Adopt the framebuffer handed over by the bootloader.
pub fn provide_boot_framebuffer(
    framebuffer: bootloader_api::info::FrameBuffer,
) -> Result<(), contract::DisplayError> {
    bootfb::provide(framebuffer)
}

/// Register the display devices and drivers with the framework.
pub fn register() {
    let Some((addr, len)) = bootfb::adopted_window() else {
        return;
    };
    let _ = registry::register_device(
        Device::platform("boot-framebuffer").with_resource(Resource::MappedMemory { addr, len }),
    );
    let _ = registry::register_driver(&bootfb::BOOT_FRAMEBUFFER_DRIVER);
}
