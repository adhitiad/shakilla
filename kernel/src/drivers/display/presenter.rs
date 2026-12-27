// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Software present path: compose layers into a display device and present.
//!
//! The presenter is the end-to-end bridge between the compositor and a
//! [`DisplayDevice`]. It composes into the device surface, then calls
//! [`DisplayDevice::present`] only after a successful compose. No heap
//! allocation happens on this path.

use super::compositor::{self, DamageRect, Layer};
use super::contract::{DisplayDevice, DisplayError};

/// Outcome of a successful present.
pub struct PresentResult {
    /// Pixels drawn by composition.
    pub damage: DamageRect,
    /// Whether the device present step was invoked.
    pub presented: bool,
}

/// Compose `layers` into `device` and present the result.
///
/// The device surface is borrowed only for composition; [`DisplayDevice::present`]
/// is called after the surface borrow is released and only when composition
/// succeeds, so a compose error never triggers a present.
pub fn present_to_device<D: DisplayDevice>(
    device: &mut D,
    layers: &[Layer<'_>],
) -> Result<PresentResult, DisplayError> {
    let damage = {
        let mut surface = device.surface()?;
        compositor::compose(&mut surface, layers)?
    };
    device.present()?;
    Ok(PresentResult {
        damage,
        presented: true,
    })
}

/// Try to present `layers` to the active boot framebuffer.
///
/// Returns `Ok(false)` when no boot framebuffer is active (explicit fallback).
/// Returns `Ok(true)` after a successful compose + present. The framebuffer lock
/// is held only for the duration of this call.
#[allow(dead_code)] // Public API for future frame pump wiring.
pub fn try_present_boot_framebuffer(layers: &[Layer<'_>]) -> Result<bool, DisplayError> {
    let mut guard = super::bootfb::ACTIVE.lock();
    present_to_optional_device(guard.as_mut(), layers)
}

fn present_to_optional_device(
    device: Option<&mut super::bootfb::BootFramebuffer>,
    layers: &[Layer<'_>],
) -> Result<bool, DisplayError> {
    let Some(device) = device else {
        return Ok(false);
    };
    present_to_device(device, layers)?;
    Ok(true)
}

const VIRTIO_SCANOUT_W: usize = 64;
const VIRTIO_SCANOUT_H: usize = 64;
const VIRTIO_SCANOUT_BYTES: usize = VIRTIO_SCANOUT_W * VIRTIO_SCANOUT_H * 4;
static VIRTIO_SCRATCH: spin::Mutex<[u8; VIRTIO_SCANOUT_BYTES]> = spin::Mutex::new([0u8; VIRTIO_SCANOUT_BYTES]);

fn virtio_scanout_info() -> super::contract::SurfaceInfo {
    super::contract::SurfaceInfo {
        width: VIRTIO_SCANOUT_W,
        height: VIRTIO_SCANOUT_H,
        pitch: VIRTIO_SCANOUT_W * 4,
        bytes_per_pixel: 4,
        format: super::contract::PixelFormat::Rgb,
        byte_len: VIRTIO_SCANOUT_BYTES,
    }
}

/// Compose `layers` into a fixed 64x64 scratch surface and present to virtio-gpu.
///
/// Returns `Ok(false)` when no virtio-gpu device is active.
pub fn try_present_virtio_gpu(layers: &[Layer<'_>]) -> Result<bool, DisplayError> {
    let info = virtio_scanout_info();
    let mut scratch = VIRTIO_SCRATCH.lock();
    // Zero the bounded scratch buffer before composing.
    for b in scratch.iter_mut() {
        *b = 0;
    }
    {
        let mut surface = super::contract::Surface::new(info, &mut scratch[..])?;
        compositor::compose(&mut surface, layers)?;
    }
    crate::drivers::virtio::gpu::try_present_frame(info, &scratch[..])
}

/// Present to virtio-gpu first, then fall back to the boot framebuffer.
#[allow(dead_code)] // Public API for future frame pump wiring.
pub fn present_with_fallback(layers: &[Layer<'_>]) -> Result<bool, DisplayError> {
    if try_present_virtio_gpu(layers)? {
        return Ok(true);
    }
    try_present_boot_framebuffer(layers)
}

pub(super) fn run_selftest() -> bool {
    present_composes_and_presents()
        && compose_error_does_not_present()
        && fallback_when_no_device()
}

pub fn run_virtio_present_selftest() -> bool {
    virtio_gpu_present_selftest()
}

fn fail(reason: &'static str) -> bool {
    crate::kprintln!("GRAPHICS_PRESENT_FAIL {}", reason);
    false
}

fn make_info(width: usize, height: usize) -> super::contract::SurfaceInfo {
    super::contract::SurfaceInfo {
        width,
        height,
        pitch: width * 4,
        bytes_per_pixel: 4,
        format: super::contract::PixelFormat::Rgb,
        byte_len: width * height * 4,
    }
}

struct MockDisplay {
    buffer: super::buffer::SurfaceBuffer,
    present_count: u32,
}

impl MockDisplay {
    fn new(width: usize, height: usize) -> Result<Self, DisplayError> {
        Ok(Self {
            buffer: super::buffer::SurfaceBuffer::new(make_info(width, height))?,
            present_count: 0,
        })
    }
}

impl DisplayDevice for MockDisplay {
    fn surface_info(&self) -> super::contract::SurfaceInfo {
        self.buffer.info()
    }

    fn surface(&mut self) -> Result<super::contract::Surface<'_>, DisplayError> {
        self.buffer.as_surface()
    }

    fn present(&mut self) -> Result<(), DisplayError> {
        self.present_count = self.present_count.saturating_add(1);
        Ok(())
    }
}

fn present_composes_and_presents() -> bool {
    let mut src = match super::buffer::SurfaceBuffer::new(make_info(2, 2)) {
        Ok(buffer) => buffer,
        Err(_) => return fail("src-alloc"),
    };
    let color = super::contract::Rgb { r: 40, g: 50, b: 60 };
    {
        let mut surface = match src.as_surface() {
            Ok(surface) => surface,
            Err(_) => return fail("src-surface"),
        };
        let mut y = 0;
        while y < 2 {
            let mut x = 0;
            while x < 2 {
                if surface.put_pixel(x, y, color).is_err() {
                    return fail("src-fill");
                }
                x += 1;
            }
            y += 1;
        }
    }
    let mut device = match MockDisplay::new(4, 4) {
        Ok(device) => device,
        Err(_) => return fail("device-alloc"),
    };
    let layer = Layer {
        info: src.info(),
        bytes: src.as_bytes(),
        src: super::contract::Rect::new(0, 0, 2, 2),
        dst_x: 1,
        dst_y: 1,
    };
    let result = match present_to_device(&mut device, &[layer]) {
        Ok(result) => result,
        Err(_) => return fail("present"),
    };
    if !result.presented {
        return fail("not-presented");
    }
    if result.damage.as_rect() != Some(super::contract::Rect::new(1, 1, 2, 2)) {
        return fail("damage");
    }
    if device.present_count != 1 {
        return fail("present-count");
    }
    let surface = match device.surface() {
        Ok(surface) => surface,
        Err(_) => return fail("dst-surface"),
    };
    if surface.get_pixel(1, 1) != Ok(color) || surface.get_pixel(2, 2) != Ok(color) {
        return fail("pixels");
    }
    if surface.get_pixel(0, 0) != Ok(super::contract::Rgb::BLACK) {
        return fail("outside");
    }
    true
}

fn compose_error_does_not_present() -> bool {
    let mut device = match MockDisplay::new(4, 4) {
        Ok(device) => device,
        Err(_) => return fail("error-device-alloc"),
    };
    let bad_info = super::contract::SurfaceInfo {
        width: 2,
        height: 2,
        pitch: 8,
        bytes_per_pixel: 4,
        format: super::contract::PixelFormat::Rgb,
        byte_len: 16,
    };
    let bad_layer = Layer {
        info: bad_info,
        bytes: &[],
        src: super::contract::Rect::new(0, 0, 1, 1),
        dst_x: 0,
        dst_y: 0,
    };
    let result = present_to_device(&mut device, &[bad_layer]);
    match result {
        Err(DisplayError::BufferTooSmall) => {}
        Err(_) => return fail("error-wrong-kind"),
        Ok(_) => return fail("error-unexpected-ok"),
    }
    if device.present_count != 0 {
        return fail("error-presented");
    }
    true
}

fn fallback_when_no_device() -> bool {
    match present_to_optional_device(None, &[]) {
        Ok(false) => true,
        Ok(true) => fail("fallback-presented"),
        Err(_) => fail("fallback-error"),
    }
}

fn virtio_gpu_present_selftest() -> bool {
    let mut src = match super::buffer::SurfaceBuffer::new(make_info(2, 2)) {
        Ok(buffer) => buffer,
        Err(_) => {
            crate::kprintln!("VIRTIO_GPU_PRESENT_FAIL src-alloc");
            return false;
        }
    };
    let color = super::contract::Rgb { r: 10, g: 200, b: 30 };
    {
        let mut surface = match src.as_surface() {
            Ok(surface) => surface,
            Err(_) => {
                crate::kprintln!("VIRTIO_GPU_PRESENT_FAIL src-surface");
                return false;
            }
        };
        if surface.fill_rect(super::contract::Rect::new(0, 0, 2, 2), color).is_err() {
            crate::kprintln!("VIRTIO_GPU_PRESENT_FAIL src-fill");
            return false;
        }
    }
    let layer = Layer {
        info: src.info(),
        bytes: src.as_bytes(),
        src: super::contract::Rect::new(0, 0, 2, 2),
        dst_x: 0,
        dst_y: 0,
    };
    match try_present_virtio_gpu(&[layer]) {
        Ok(true) => {
            crate::kprintln!("VIRTIO_GPU_PRESENT_OK");
            true
        }
        Ok(false) => {
            crate::kprintln!("VIRTIO_GPU_PRESENT_FAIL no-device");
            false
        }
        Err(_) => {
            crate::kprintln!("VIRTIO_GPU_PRESENT_FAIL present-error");
            false
        }
    }
}
