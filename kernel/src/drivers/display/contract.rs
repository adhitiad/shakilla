// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Low-level framebuffer/display contract.
//!
//! A display surface is a CPU-writable pixel buffer with an explicit pitch and
//! pixel format. Drivers implement [`DisplayDevice`] for their hardware; the
//! graphics layer (TASK-19) consumes the contract and never touches hardware
//! registers. Every drawing operation is bounds-checked: a coordinate outside
//! the surface is an error, never a silent write.

/// Error returned by display operations.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DisplayError {
    /// Zero width, height or bytes per pixel.
    EmptySurface,
    /// Pitch smaller than one scanline of pixels.
    InvalidPitch,
    /// Bytes per pixel outside 1..=4.
    InvalidBpp,
    /// Buffer shorter than `pitch * height`.
    BufferTooSmall,
    /// Requested allocation exceeds the bounded surface limit.
    TooLarge,
    /// Pixel format has no writer.
    UnsupportedFormat,
    /// Coordinate or rectangle outside the surface.
    OutOfBounds,
    /// A drawn value did not read back as written.
    SelfTestFailed,
}

/// Color encoding of a surface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PixelFormat {
    /// One byte red, then green, then blue.
    Rgb,
    /// One byte blue, then green, then red.
    Bgr,
    /// Single grayscale byte.
    Gray,
}

/// 24-bit color used by the drawing API.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };

    /// Human-readable marker color.
    pub fn magenta() -> Self {
        Self {
            r: 255,
            g: 0,
            b: 255,
        }
    }

    /// BT.601 luma used by grayscale surfaces.
    pub fn luma(self) -> u8 {
        ((self.r as u32 * 77 + self.g as u32 * 150 + self.b as u32 * 29) >> 8) as u8
    }

    /// The color as a surface of `format` reads it back.
    pub fn representable(self, format: PixelFormat) -> Self {
        match format {
            PixelFormat::Gray => {
                let luma = self.luma();
                Self {
                    r: luma,
                    g: luma,
                    b: luma,
                }
            }
            PixelFormat::Rgb | PixelFormat::Bgr => self,
        }
    }
}

/// Geometry of one surface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SurfaceInfo {
    pub width: usize,
    pub height: usize,
    /// Bytes between the start of two scanlines; at least
    /// `width * bytes_per_pixel`.
    pub pitch: usize,
    pub bytes_per_pixel: usize,
    pub format: PixelFormat,
    /// Total mapped bytes; at least `pitch * height`.
    pub byte_len: usize,
}

impl SurfaceInfo {
    /// Reject geometry that cannot describe a writable surface.
    pub fn validate(&self) -> Result<(), DisplayError> {
        if self.width == 0 || self.height == 0 {
            return Err(DisplayError::EmptySurface);
        }
        if self.bytes_per_pixel == 0 || self.bytes_per_pixel > 4 {
            return Err(DisplayError::InvalidBpp);
        }
        if self.pitch < self.width * self.bytes_per_pixel {
            return Err(DisplayError::InvalidPitch);
        }
        match self.pitch.checked_mul(self.height) {
            Some(needed) if self.byte_len >= needed => Ok(()),
            _ => Err(DisplayError::BufferTooSmall),
        }
    }
}

/// Rectangle in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Rect {
    pub fn new(x: usize, y: usize, width: usize, height: usize) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Bounds-checked view over a display surface.
pub struct Surface<'a> {
    info: SurfaceInfo,
    memory: &'a mut [u8],
}

impl<'a> Surface<'a> {
    /// Wrap a buffer. The buffer must cover at least `info.byte_len` bytes.
    pub fn new(info: SurfaceInfo, memory: &'a mut [u8]) -> Result<Self, DisplayError> {
        info.validate()?;
        if memory.len() < info.byte_len {
            return Err(DisplayError::BufferTooSmall);
        }
        Ok(Self { info, memory })
    }

    pub fn info(&self) -> SurfaceInfo {
        self.info
    }

    fn pixel_offset(&self, x: usize, y: usize) -> Result<usize, DisplayError> {
        if x >= self.info.width || y >= self.info.height {
            return Err(DisplayError::OutOfBounds);
        }
        let offset = y * self.info.pitch + x * self.info.bytes_per_pixel;
        if offset + self.info.bytes_per_pixel > self.memory.len() {
            return Err(DisplayError::OutOfBounds);
        }
        Ok(offset)
    }

    /// Write one pixel in the surface's native format.
    pub fn put_pixel(&mut self, x: usize, y: usize, color: Rgb) -> Result<(), DisplayError> {
        let offset = self.pixel_offset(x, y)?;
        let bpp = self.info.bytes_per_pixel;
        let (first, second, third) = match self.info.format {
            PixelFormat::Rgb => (color.r, color.g, color.b),
            PixelFormat::Bgr => (color.b, color.g, color.r),
            PixelFormat::Gray => {
                let luma = color.luma();
                (luma, luma, luma)
            }
        };
        let pixel = &mut self.memory[offset..offset + bpp];
        pixel[0] = first;
        if bpp > 1 {
            pixel[1] = second;
        }
        if bpp > 2 {
            pixel[2] = third;
        }
        for byte in pixel.iter_mut().skip(3) {
            *byte = 0;
        }
        Ok(())
    }

    /// Read one pixel back as 24-bit color.
    pub fn get_pixel(&self, x: usize, y: usize) -> Result<Rgb, DisplayError> {
        let offset = self.pixel_offset(x, y)?;
        let bpp = self.info.bytes_per_pixel;
        let pixel = &self.memory[offset..offset + bpp];
        let second = if bpp > 1 { pixel[1] } else { 0 };
        let third = if bpp > 2 { pixel[2] } else { 0 };
        Ok(match self.info.format {
            PixelFormat::Rgb => Rgb {
                r: pixel[0],
                g: second,
                b: third,
            },
            PixelFormat::Bgr => Rgb {
                r: third,
                g: second,
                b: pixel[0],
            },
            PixelFormat::Gray => Rgb {
                r: pixel[0],
                g: pixel[0],
                b: pixel[0],
            },
        })
    }

    /// Fill a rectangle, rejecting any part outside the surface.
    pub fn fill_rect(&mut self, rect: Rect, color: Rgb) -> Result<(), DisplayError> {
        if rect.is_empty() {
            return Ok(());
        }
        let right = rect.x.checked_add(rect.width).ok_or(DisplayError::OutOfBounds)?;
        let bottom = rect.y.checked_add(rect.height).ok_or(DisplayError::OutOfBounds)?;
        if right > self.info.width || bottom > self.info.height {
            return Err(DisplayError::OutOfBounds);
        }
        for y in rect.y..bottom {
            for x in rect.x..right {
                self.put_pixel(x, y, color)?;
            }
        }
        Ok(())
    }
}

/// Contract implemented by every display driver.
///
/// `surface` hands out exclusive access to the drawable pixels; `present`
/// makes them visible on devices where the framebuffer is not the scanout
/// (for example a GPU resource that must be flushed). Linear framebuffers
/// implement `present` as a no-op.
pub trait DisplayDevice {
    /// Geometry and format of the drawable surface.
    fn surface_info(&self) -> SurfaceInfo;
    /// Exclusive access to the drawable pixels.
    fn surface(&mut self) -> Result<Surface<'_>, DisplayError>;
    /// Push drawn content to the display.
    fn present(&mut self) -> Result<(), DisplayError>;
}
