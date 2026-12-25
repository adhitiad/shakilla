// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Boot framebuffer display driver.
//!
//! The bootloader maps the firmware framebuffer (VBE on BIOS, GOP on UEFI)
//! into the kernel address space and hands over the bytes; this driver adopts
//! that mapping, validates the geometry and exposes it through the display
//! contract. The firmware owns the mode: there is no mode setting here.
//!
//! Self-test: draw an 8x8 marker in the top-left corner, read every pixel
//! back, restore the original pixels and verify the restore. The visible
//! screen is left unchanged.

use super::contract::{DisplayDevice, DisplayError, PixelFormat, Rect, Rgb, Surface, SurfaceInfo};use crate::drivers::framework::driver::{Driver, DriverError};
use crate::drivers::framework::device::{Device, Match};
use bootloader_api::info::{FrameBuffer, FrameBufferInfo, PixelFormat as BootPixelFormat};
use spin::Mutex;

pub static BOOT_FRAMEBUFFER_DRIVER: BootFramebufferDriver = BootFramebufferDriver;

/// Adopted but not yet started; filled by [`provide`].
static PENDING: Mutex<Option<BootFramebuffer>> = Mutex::new(None);
/// Started display device.
pub static ACTIVE: Mutex<Option<BootFramebuffer>> = Mutex::new(None);

/// Adopt the bootloader framebuffer. Called from `kernel_main` before the
/// driver framework binds devices.
pub fn provide(framebuffer: FrameBuffer) -> Result<(), DisplayError> {
    let info = framebuffer.info();
    let memory = framebuffer.into_buffer();
    let adopted = BootFramebuffer::adopt(memory, info)?;
    *PENDING.lock() = Some(adopted);
    Ok(())
}

/// Virtual window of the adopted framebuffer, if any.
pub fn adopted_window() -> Option<(u64, u64)> {
    PENDING.lock().as_ref().map(|framebuffer| framebuffer.window())
}

/// One firmware-provided linear framebuffer.
pub struct BootFramebuffer {
    memory: &'static mut [u8],
    info: SurfaceInfo,
}

impl BootFramebuffer {
    fn adopt(memory: &'static mut [u8], info: FrameBufferInfo) -> Result<Self, DisplayError> {
        let format = match info.pixel_format {
            BootPixelFormat::Rgb => PixelFormat::Rgb,
            BootPixelFormat::Bgr => PixelFormat::Bgr,
            BootPixelFormat::U8 => PixelFormat::Gray,
            _ => return Err(DisplayError::UnsupportedFormat),
        };
        let surface = SurfaceInfo {
            width: info.width,
            height: info.height,
            // bootloader_api reports the stride in pixels; the contract uses
            // bytes per scanline.
            pitch: info.stride.saturating_mul(info.bytes_per_pixel),
            bytes_per_pixel: info.bytes_per_pixel,
            format,
            byte_len: info.byte_len,
        };
        surface.validate()?;
        if memory.len() < info.byte_len {
            return Err(DisplayError::BufferTooSmall);
        }
        Ok(Self {
            memory,
            info: surface,
        })
    }

    fn window(&self) -> (u64, u64) {
        (self.memory.as_ptr() as u64, self.info.byte_len as u64)
    }
}

impl DisplayDevice for BootFramebuffer {
    fn surface_info(&self) -> SurfaceInfo {
        self.info
    }

    fn surface(&mut self) -> Result<Surface<'_>, DisplayError> {
        Surface::new(self.info, &mut *self.memory)
    }

    fn present(&mut self) -> Result<(), DisplayError> {
        // A linear framebuffer is the scanout; nothing to flush.
        Ok(())
    }
}

/// Framework adapter for the boot framebuffer.
pub struct BootFramebufferDriver;

impl Driver for BootFramebufferDriver {
    fn name(&self) -> &'static str {
        "boot-framebuffer"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::Platform("boot-framebuffer"))
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.mapped_memory().is_some()
            && PENDING.lock().is_some()
            && ACTIVE.lock().is_none()
        {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        match self.try_start() {
            Ok(info) => {
                crate::kprintln!("FRAMEBUFFER_OK {}x{}", info.width, info.height);
                Ok(())
            }
            Err(error) => {
                crate::kprintln!("FRAMEBUFFER_FAIL {}", error.as_str());
                Err(error)
            }
        }
    }

    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        // The framebuffer contents survive; the firmware owns the mode.
        Ok(())
    }

    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        *ACTIVE.lock() = None;
        Ok(())
    }
}

impl BootFramebufferDriver {
    fn try_start(&self) -> Result<SurfaceInfo, DriverError> {
        let mut framebuffer = PENDING.lock().take().ok_or(DriverError::NoDevice)?;
        selftest(&mut framebuffer).map_err(|error| match error {
            DisplayError::SelfTestFailed => DriverError::Internal("framebuffer-readback"),
            _ => DriverError::Internal("framebuffer-selftest"),
        })?;
        let info = framebuffer.surface_info();
        *ACTIVE.lock() = Some(framebuffer);
        Ok(info)
    }
}

/// Draw, verify, restore and verify the restore on the real surface.
fn selftest(framebuffer: &mut BootFramebuffer) -> Result<(), DisplayError> {
    let mut original = [Rgb::BLACK; 64];
    {
        let mut surface = framebuffer.surface()?;
        let info = surface.info();
        let width = 8.min(info.width);
        let height = 8.min(info.height);
        let marker = Rgb::magenta().representable(info.format);

        for y in 0..height {
            for x in 0..width {
                original[y * 8 + x] = surface.get_pixel(x, y)?;
            }
        }
        surface.fill_rect(Rect::new(0, 0, width, height), Rgb::magenta())?;
        for y in 0..height {
            for x in 0..width {
                if surface.get_pixel(x, y)? != marker {
                    restore(&mut surface, &original, width, height)?;
                    return Err(DisplayError::SelfTestFailed);
                }
            }
        }
        restore(&mut surface, &original, width, height)?;
        for y in 0..height {
            for x in 0..width {
                if surface.get_pixel(x, y)? != original[y * 8 + x] {
                    return Err(DisplayError::SelfTestFailed);
                }
            }
        }
    }
    framebuffer.present()
}

fn restore(
    surface: &mut Surface<'_>,
    original: &[Rgb; 64],
    width: usize,
    height: usize,
) -> Result<(), DisplayError> {
    for y in 0..height {
        for x in 0..width {
            surface.put_pixel(x, y, original[y * 8 + x])?;
        }
    }
    Ok(())
}
