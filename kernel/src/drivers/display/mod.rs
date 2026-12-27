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
pub mod buffer;
pub mod compositor;
pub mod contract;
pub mod frame;
pub mod gpu_contract;
pub mod presenter;
mod selftest;

use crate::drivers::framework::device::{Device, Resource};
use crate::drivers::framework::registry;
use contract::DisplayDevice;

/// Adopt the framebuffer handed over by the bootloader.
pub fn provide_boot_framebuffer(
    framebuffer: bootloader_api::info::FrameBuffer,
) -> Result<(), contract::DisplayError> {
    bootfb::provide(framebuffer)
}

/// Register the display devices and drivers with the framework.
pub fn register() {
    selftest::run();
    let compositor_ok = compositor::run_selftest() && frame::run_selftest();
    if compositor_ok {
        crate::kprintln!("GRAPHICS_COMPOSITOR_OK");
    }
    if presenter::run_selftest() {
        crate::kprintln!("GRAPHICS_PRESENT_OK");
    }
    if gpu_contract::run_selftest() {
        crate::kprintln!("GRAPHICS_GPU_CONTRACT_OK");
    }
    let Some((addr, len)) = bootfb::adopted_window() else {
        return;
    };
    let _ = registry::register_device(
        Device::platform("boot-framebuffer").with_resource(Resource::MappedMemory { addr, len }),
    );
    let _ = registry::register_driver(&bootfb::BOOT_FRAMEBUFFER_DRIVER);
}

/// Report detected display/GPU devices (honest: QEMU evidence only).
fn report() {
    let bootfb = bootfb::adopted_window().is_some();
    let virtio_gpu = crate::drivers::virtio::gpu::is_active();
    let total = (bootfb as usize) + (virtio_gpu as usize);
    let selected = if virtio_gpu {
        "virtio-gpu"
    } else if bootfb {
        "bootfb"
    } else {
        "none"
    };
    let fallback = if total > 1 { "single-gpu+software" } else { "software" };
    // Per-device report: VRAM size not exposed by minimal bootfb/virtio-gpu path.
    if bootfb {
        crate::kprintln!("GRAPHICS_DEVICE name=bootfb kind=framebuffer vram_kib=unavailable active={}", (!virtio_gpu) as u8);
    }
    if virtio_gpu {
        crate::kprintln!("GRAPHICS_DEVICE name=virtio-gpu kind=virtio-gpu-2d vram_kib=unavailable active=1");
    }
    if total > 1 {
        crate::kprintln!("GRAPHICS_GPU_FALLBACK selected={} reason=multi-gpu-single-active", selected);
    }
    crate::kprintln!(
        "GRAPHICS_REPORT_OK devices={} bootfb={} virtio_gpu={} selected={} fallback={} vram_kib=unavailable",
        total,
        bootfb as u8,
        virtio_gpu as u8,
        selected,
        fallback
    );
}

/// Run virtio-gpu present selftest after GPU driver bind.
pub fn run_virtio_present_selftest() -> bool {
    let ok = presenter::run_virtio_present_selftest();
    report();
    ok
}

/// Clear the framebuffer to prevent VRAM data remanence on shutdown.
pub fn clear_framebuffer() {
    use contract::Rgb;
    if let Some(mut fb) = bootfb::ACTIVE.lock().take() {
        if let Ok(mut surface) = fb.surface() {
            let info = surface.info();
            for y in 0..info.height {
                for x in 0..info.width {
                    let _ = surface.put_pixel(x, y, Rgb::BLACK);
                }
            }
            fb.present().ok();
        }
    }
}
