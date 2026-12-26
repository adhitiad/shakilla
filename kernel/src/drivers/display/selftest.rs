// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Deterministic off-screen self-test for the display surface contract.
//!
//! Runs against [`SurfaceBuffer`] only; it never touches the boot framebuffer
//! or any physical display and leaves no global state behind.

use super::buffer::{SurfaceBuffer, MAX_SURFACE_BYTES};
use super::contract::{DisplayError, PixelFormat, Rect, Rgb, SurfaceInfo};

pub(super) fn run() {
    if !invalid_geometry_rejected() {
        return;
    }
    if !too_large_rejected() {
        return;
    }
    if !pixel_roundtrip() {
        return;
    }
    if !bounds_checked() {
        return;
    }
    if !stride_padding_untouched() {
        return;
    }
    if !zero_size_rect_noop() {
        return;
    }
    crate::kprintln!("GRAPHICS_SURFACE_OK");
}

fn fail(reason: &'static str) -> bool {
    crate::kprintln!("GRAPHICS_SURFACE_FAIL {}", reason);
    false
}

fn valid_info(format: PixelFormat) -> SurfaceInfo {
    let bytes_per_pixel = match format {
        PixelFormat::Gray => 1,
        PixelFormat::Rgb | PixelFormat::Bgr => 4,
    };
    SurfaceInfo {
        width: 2,
        height: 2,
        pitch: 2 * bytes_per_pixel,
        bytes_per_pixel,
        format,
        byte_len: 2 * 2 * bytes_per_pixel,
    }
}

fn invalid_geometry_rejected() -> bool {
    let mut info = valid_info(PixelFormat::Rgb);
    info.width = 0;
    if !matches!(SurfaceBuffer::new(info), Err(DisplayError::EmptySurface)) {
        return fail("width-zero");
    }

    let mut info = valid_info(PixelFormat::Rgb);
    info.pitch = info.width * info.bytes_per_pixel - 1;
    if !matches!(SurfaceBuffer::new(info), Err(DisplayError::InvalidPitch)) {
        return fail("bad-pitch");
    }

    let mut info = valid_info(PixelFormat::Rgb);
    info.bytes_per_pixel = 0;
    info.pitch = 0;
    info.byte_len = 0;
    if !matches!(SurfaceBuffer::new(info), Err(DisplayError::InvalidBpp)) {
        return fail("bad-bpp");
    }

    let mut info = valid_info(PixelFormat::Rgb);
    info.byte_len = info.pitch * info.height - 1;
    if !matches!(
        SurfaceBuffer::new(info),
        Err(DisplayError::BufferTooSmall)
    ) {
        return fail("buffer-too-small");
    }

    true
}

fn too_large_rejected() -> bool {
    let info = SurfaceInfo {
        width: 1,
        height: 1,
        pitch: 4,
        bytes_per_pixel: 4,
        format: PixelFormat::Rgb,
        // Passes geometry validation (needed == 4) but exceeds the cap.
        byte_len: MAX_SURFACE_BYTES + 1,
    };
    if !matches!(SurfaceBuffer::new(info), Err(DisplayError::TooLarge)) {
        return fail("too-large");
    }
    true
}

fn pixel_roundtrip() -> bool {
    let color = Rgb {
        r: 10,
        g: 20,
        b: 200,
    };

    for format in [PixelFormat::Rgb, PixelFormat::Bgr, PixelFormat::Gray] {
        let info = valid_info(format);
        let mut buffer = match SurfaceBuffer::new(info) {
            Ok(buffer) => buffer,
            Err(_) => return fail("roundtrip-alloc"),
        };
        if buffer.info() != info {
            return fail("roundtrip-info");
        }
        {
            let mut surface = match buffer.as_surface() {
                Ok(surface) => surface,
                Err(_) => return fail("roundtrip-surface"),
            };
            if surface.put_pixel(1, 0, color).is_err() {
                return fail("roundtrip-put");
            }
            let got = match surface.get_pixel(1, 0) {
                Ok(pixel) => pixel,
                Err(_) => return fail("roundtrip-get"),
            };
            let expected = color.representable(format);
            if got != expected {
                return fail("roundtrip-mismatch");
            }
        }
        // Spot-check the raw bytes for Gray to confirm luma encoding landed.
        if format == PixelFormat::Gray {
            let expected = color.representable(format).r;
            let bytes = buffer.as_bytes();
            // (x=1, y=0) with pitch == width*bpp == 2*1 => offset 1.
            if bytes[1] != expected {
                return fail("roundtrip-gray-byte");
            }
        }
    }

    true
}

fn bounds_checked() -> bool {
    let mut buffer = match SurfaceBuffer::new(valid_info(PixelFormat::Rgb)) {
        Ok(buffer) => buffer,
        Err(_) => return fail("bounds-alloc"),
    };
    let mut surface = match buffer.as_surface() {
        Ok(surface) => surface,
        Err(_) => return fail("bounds-surface"),
    };
    let color = Rgb { r: 1, g: 2, b: 3 };

    if surface.put_pixel(2, 0, color) != Err(DisplayError::OutOfBounds) {
        return fail("put-oob-x");
    }
    if surface.put_pixel(0, 2, color) != Err(DisplayError::OutOfBounds) {
        return fail("put-oob-y");
    }
    if surface.get_pixel(2, 0) != Err(DisplayError::OutOfBounds) {
        return fail("get-oob-x");
    }
    if surface.get_pixel(0, 2) != Err(DisplayError::OutOfBounds) {
        return fail("get-oob-y");
    }

    // Out-of-bounds fill must fail and must not panic or mutate in-bounds pixels.
    if surface.fill_rect(Rect::new(1, 1, 2, 1), color) != Err(DisplayError::OutOfBounds) {
        return fail("fill-oob");
    }
    if surface.get_pixel(0, 0) != Ok(Rgb::BLACK) {
        return fail("fill-oob-mutated");
    }

    true
}

fn stride_padding_untouched() -> bool {
    // pitch (16) > width*bpp (8), so bytes 8..16 on row 0 are padding.
    let info = SurfaceInfo {
        width: 2,
        height: 2,
        pitch: 16,
        bytes_per_pixel: 4,
        format: PixelFormat::Rgb,
        byte_len: 32,
    };
    let mut buffer = match SurfaceBuffer::new(info) {
        Ok(buffer) => buffer,
        Err(_) => return fail("stride-alloc"),
    };
    // Mark a padding byte so we can detect accidental writes.
    buffer.as_bytes_mut()[8] = 0xAA;
    {
        let mut surface = match buffer.as_surface() {
            Ok(surface) => surface,
            Err(_) => return fail("stride-surface"),
        };
        let color = Rgb {
            r: 9,
            g: 8,
            b: 7,
        };
        if surface.put_pixel(1, 0, color).is_err() {
            return fail("stride-put");
        }
        let got = match surface.get_pixel(1, 0) {
            Ok(pixel) => pixel,
            Err(_) => return fail("stride-get"),
        };
        if got != color {
            return fail("stride-mismatch");
        }
    }

    // Padding byte just past row 0's pixel data must remain untouched.
    if buffer.as_bytes()[8] != 0xAA {
        return fail("stride-padding-touched");
    }
    true
}

fn zero_size_rect_noop() -> bool {
    let mut buffer = match SurfaceBuffer::new(valid_info(PixelFormat::Rgb)) {
        Ok(buffer) => buffer,
        Err(_) => return fail("zero-rect-alloc"),
    };
    let mut surface = match buffer.as_surface() {
        Ok(surface) => surface,
        Err(_) => return fail("zero-rect-surface"),
    };

    if surface.fill_rect(Rect::new(0, 0, 0, 0), Rgb { r: 1, g: 2, b: 3 }).is_err() {
        return fail("zero-rect-err");
    }
    // Also a zero-size rect at an out-of-bounds origin is a no-op (no write).
    if surface
        .fill_rect(Rect::new(10, 10, 0, 5), Rgb { r: 1, g: 2, b: 3 })
        .is_err()
    {
        return fail("zero-rect-oob-origin");
    }
    if surface.get_pixel(0, 0) != Ok(Rgb::BLACK) {
        return fail("zero-rect-mutated");
    }
    true
}
