// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Owned, heap-backed off-screen display surface.
//!
//! [`SurfaceBuffer`] owns validated pixel memory and hands out bounds-checked
//! [`Surface`] views for drawing. The allocation is bounded by
//! [`MAX_SURFACE_BYTES`] so an oversized request fails explicitly instead of
//! exhausting the kernel heap.

use alloc::boxed::Box;

use super::contract::{DisplayError, Surface, SurfaceInfo};

/// Hard cap on a single off-screen surface allocation.
pub const MAX_SURFACE_BYTES: usize = 64 * 1024 * 1024;

/// Owned pixel buffer that can be drawn through a [`Surface`] view.
pub struct SurfaceBuffer {
    info: SurfaceInfo,
    pixels: Box<[u8]>,
}

impl SurfaceBuffer {
    /// Allocate a zeroed off-screen buffer described by `info`.
    ///
    /// The geometry is validated first; an oversized or zero-sized buffer is
    /// rejected with [`DisplayError::TooLarge`].
    pub fn new(info: SurfaceInfo) -> Result<Self, DisplayError> {
        info.validate()?;
        let size = info.byte_len;
        if size == 0 || size > MAX_SURFACE_BYTES {
            return Err(DisplayError::TooLarge);
        }
        let pixels = alloc::vec![0u8; size].into_boxed_slice();
        Ok(Self { info, pixels })
    }

    /// Geometry and format of the owned surface.
    pub fn info(&self) -> SurfaceInfo {
        self.info
    }

    /// Borrow the buffer as a bounds-checked drawing surface.
    pub fn as_surface(&mut self) -> Result<Surface<'_>, DisplayError> {
        Surface::new(self.info, &mut self.pixels)
    }

    /// Read-only access to the backing pixel bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.pixels
    }

    /// Mutable access to the backing pixel bytes.
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }
}
