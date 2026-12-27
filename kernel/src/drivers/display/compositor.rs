// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Bounded software compositor: ordered opaque layers with clipping and damage.
//!
//! Composition copies pixels into a target [`Surface`] and reports the union of
//! pixels actually drawn. No heap allocation happens in the compose path.

use super::buffer::SurfaceBuffer;
use super::contract::{DisplayError, PixelFormat, Rect, Rgb, Surface, SurfaceInfo};

/// Maximum number of layers accepted by one [`compose`] call.
#[allow(dead_code)] // Wired by Task 2 (frame/compositor integration).
pub const MAX_LAYERS: usize = 8;

/// Union of pixels drawn into a target surface.
#[allow(dead_code)] // Wired by Task 2 (frame/compositor integration).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DamageRect {
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
    has_area: bool,
}

impl DamageRect {
    /// An empty damage region (nothing drawn).
    #[allow(dead_code)] // Wired by Task 2.
    pub fn empty() -> Self {
        Self { min_x: 0, min_y: 0, max_x: 0, max_y: 0, has_area: false }
    }

    /// Whether no pixels were drawn.
    #[allow(dead_code)] // Wired by Task 2.
    pub fn is_empty(&self) -> bool {
        !self.has_area
    }

    /// Expand damage to include `rect`. Empty rects are ignored.
    #[allow(dead_code)] // Wired by Task 2.
    pub fn add_rect(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }
        let Some(right) = rect.x.checked_add(rect.width) else { return; };
        let Some(bottom) = rect.y.checked_add(rect.height) else { return; };
        if !self.has_area {
            self.min_x = rect.x;
            self.min_y = rect.y;
            self.max_x = right;
            self.max_y = bottom;
            self.has_area = true;
            return;
        }
        if rect.x < self.min_x { self.min_x = rect.x; }
        if rect.y < self.min_y { self.min_y = rect.y; }
        if right > self.max_x { self.max_x = right; }
        if bottom > self.max_y { self.max_y = bottom; }
    }

    /// The damage as a rectangle, or `None` when empty.
    #[allow(dead_code)] // Wired by Task 2.
    pub fn as_rect(&self) -> Option<Rect> {
        if !self.has_area {
            return None;
        }
        Some(Rect::new(self.min_x, self.min_y, self.max_x - self.min_x, self.max_y - self.min_y))
    }

    /// Clamp damage to a target of `width` by `height` pixels.
    #[allow(dead_code)] // Wired by Task 2.
    pub fn clamp_to(&mut self, width: usize, height: usize) {
        if !self.has_area {
            return;
        }
        if self.min_x > width { self.min_x = width; }
        if self.min_y > height { self.min_y = height; }
        if self.max_x > width { self.max_x = width; }
        if self.max_y > height { self.max_y = height; }
        if self.min_x >= self.max_x || self.min_y >= self.max_y {
            *self = Self::empty();
        }
    }
}

/// One borrowed source layer to compose into a target surface.
#[allow(dead_code)] // Wired by Task 2 (frame/compositor integration).
#[derive(Clone, Copy, Debug)]
pub struct Layer<'a> {
    pub info: SurfaceInfo,
    pub bytes: &'a [u8],
    pub src: Rect,
    pub dst_x: usize,
    pub dst_y: usize,
}

/// Compose `layers` in order into `target`, returning drawn damage.
///
/// Later layers overwrite earlier layers. Pixels outside the target are
/// skipped. The operation is bounded and performs no heap allocation.
#[allow(dead_code)] // Wired by Task 2 (frame/compositor integration).
pub fn compose(target: &mut Surface<'_>, layers: &[Layer<'_>]) -> Result<DamageRect, DisplayError> {
    if layers.len() > MAX_LAYERS {
        return Err(DisplayError::TooLarge);
    }
    let mut damage = DamageRect::empty();
    let target_info = target.info();
    for layer in layers {
        if let Some(rect) = blit_layer(target, target_info, layer)? {
            damage.add_rect(rect);
        }
    }
    Ok(damage)
}

#[allow(dead_code)] // Used by compose (Task 2 wiring).
fn blit_layer(
    target: &mut Surface<'_>,
    target_info: SurfaceInfo,
    layer: &Layer<'_>,
) -> Result<Option<Rect>, DisplayError> {
    layer.info.validate()?;
    if layer.bytes.len() < layer.info.byte_len {
        return Err(DisplayError::BufferTooSmall);
    }
    if layer.src.is_empty() {
        return Ok(None);
    }

    let src_right = layer.src.x.checked_add(layer.src.width).ok_or(DisplayError::OutOfBounds)?;
    let src_bottom = layer.src.y.checked_add(layer.src.height).ok_or(DisplayError::OutOfBounds)?;
    let draw_left = layer.src.x;
    let draw_top = layer.src.y;
    let draw_right = src_right.min(layer.info.width);
    let draw_bottom = src_bottom.min(layer.info.height);
    if draw_left >= draw_right || draw_top >= draw_bottom {
        return Ok(None);
    }

    let offset_x = draw_left - layer.src.x;
    let offset_y = draw_top - layer.src.y;
    let Some(dst_left) = layer.dst_x.checked_add(offset_x) else { return Ok(None); };
    let Some(dst_top) = layer.dst_y.checked_add(offset_y) else { return Ok(None); };
    let copy_width = draw_right - draw_left;
    let copy_height = draw_bottom - draw_top;
    let dst_right = match dst_left.checked_add(copy_width) {
        Some(value) => value.min(target_info.width),
        None => target_info.width,
    };
    let dst_bottom = match dst_top.checked_add(copy_height) {
        Some(value) => value.min(target_info.height),
        None => target_info.height,
    };
    if dst_left >= target_info.width || dst_top >= target_info.height {
        return Ok(None);
    }
    if dst_left >= dst_right || dst_top >= dst_bottom {
        return Ok(None);
    }

    let mut sy = draw_top;
    let mut dy = dst_top;
    while dy < dst_bottom {
        let mut sx = draw_left;
        let mut dx = dst_left;
        while dx < dst_right {
            let color = read_pixel(layer.info, layer.bytes, sx, sy)?;
            target.put_pixel(dx, dy, color)?;
            sx += 1;
            dx += 1;
        }
        sy += 1;
        dy += 1;
    }
    let _ = sy;
    Ok(Some(Rect::new(dst_left, dst_top, dst_right - dst_left, dst_bottom - dst_top)))
}

#[allow(dead_code)] // Used by compose (Task 2 wiring).
fn read_pixel(info: SurfaceInfo, bytes: &[u8], x: usize, y: usize) -> Result<Rgb, DisplayError> {
    if x >= info.width || y >= info.height {
        return Err(DisplayError::OutOfBounds);
    }
    let row_offset = y.checked_mul(info.pitch).ok_or(DisplayError::OutOfBounds)?;
    let pixel_offset = x.checked_mul(info.bytes_per_pixel).ok_or(DisplayError::OutOfBounds)?;
    let offset = row_offset.checked_add(pixel_offset).ok_or(DisplayError::OutOfBounds)?;
    let end = offset.checked_add(info.bytes_per_pixel).ok_or(DisplayError::OutOfBounds)?;
    if end > bytes.len() {
        return Err(DisplayError::OutOfBounds);
    }
    let pixel = &bytes[offset..end];
    let bpp = info.bytes_per_pixel;
    let second = if bpp > 1 { pixel[1] } else { 0 };
    let third = if bpp > 2 { pixel[2] } else { 0 };
    Ok(match info.format {
        PixelFormat::Rgb => Rgb { r: pixel[0], g: second, b: third },
        PixelFormat::Bgr => Rgb { r: third, g: second, b: pixel[0] },
        PixelFormat::Gray => Rgb { r: pixel[0], g: pixel[0], b: pixel[0] },
    })
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn fail(reason: &'static str) -> bool {
    crate::kprintln!("GRAPHICS_COMPOSITOR_FAIL {}", reason);
    false
}

#[allow(dead_code)] // Wired by Task 2 (frame/compositor integration).
pub(super) fn run_selftest() -> bool {
    empty_layers_no_damage()
        && single_layer_copied()
        && clipped_at_target_edge()
        && overlapping_layers_respect_order()
        && out_of_bounds_src_handled()
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn make_target(width: usize, height: usize) -> Result<SurfaceBuffer, DisplayError> {
    SurfaceBuffer::new(SurfaceInfo {
        width,
        height,
        pitch: width * 4,
        bytes_per_pixel: 4,
        format: PixelFormat::Rgb,
        byte_len: width * height * 4,
    })
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn fill_buffer(buffer: &mut SurfaceBuffer, color: Rgb) -> Result<(), DisplayError> {
    let info = buffer.info();
    let mut surface = buffer.as_surface()?;
    let mut y = 0;
    while y < info.height {
        let mut x = 0;
        while x < info.width {
            surface.put_pixel(x, y, color)?;
            x += 1;
        }
        y += 1;
    }
    Ok(())
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn empty_layers_no_damage() -> bool {
    let mut target = match make_target(4, 4) {
        Ok(buffer) => buffer,
        Err(_) => return fail("empty-target-alloc"),
    };
    let mut surface = match target.as_surface() {
        Ok(surface) => surface,
        Err(_) => return fail("empty-target-surface"),
    };
    let damage = match compose(&mut surface, &[]) {
        Ok(damage) => damage,
        Err(_) => return fail("empty-compose"),
    };
    if !damage.is_empty() || damage.as_rect().is_some() {
        return fail("empty-damage");
    }
    true
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn single_layer_copied() -> bool {
    let mut src = match make_target(2, 2) { Ok(b) => b, Err(_) => return fail("single-src-alloc") };
    let color = Rgb { r: 10, g: 20, b: 30 };
    if fill_buffer(&mut src, color).is_err() { return fail("single-src-fill"); }
    let mut dst = match make_target(4, 4) { Ok(b) => b, Err(_) => return fail("single-dst-alloc") };
    let layer = Layer { info: src.info(), bytes: src.as_bytes(), src: Rect::new(0, 0, 2, 2), dst_x: 1, dst_y: 1 };
    let mut surface = match dst.as_surface() { Ok(s) => s, Err(_) => return fail("single-dst-surface") };
    let damage = match compose(&mut surface, &[layer]) { Ok(d) => d, Err(_) => return fail("single-compose") };
    if damage.as_rect() != Some(Rect::new(1, 1, 2, 2)) { return fail("single-damage"); }
    if surface.get_pixel(1, 1) != Ok(color) || surface.get_pixel(2, 2) != Ok(color) { return fail("single-copied"); }
    if surface.get_pixel(0, 0) != Ok(Rgb::BLACK) { return fail("single-outside"); }
    true
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn clipped_at_target_edge() -> bool {
    let mut src = match make_target(2, 2) { Ok(b) => b, Err(_) => return fail("clip-src-alloc") };
    let color = Rgb { r: 200, g: 10, b: 10 };
    if fill_buffer(&mut src, color).is_err() { return fail("clip-src-fill"); }
    let mut dst = match make_target(3, 3) { Ok(b) => b, Err(_) => return fail("clip-dst-alloc") };
    let layer = Layer { info: src.info(), bytes: src.as_bytes(), src: Rect::new(0, 0, 2, 2), dst_x: 2, dst_y: 2 };
    let mut surface = match dst.as_surface() { Ok(s) => s, Err(_) => return fail("clip-dst-surface") };
    let damage = match compose(&mut surface, &[layer]) { Ok(d) => d, Err(_) => return fail("clip-compose") };
    if damage.as_rect() != Some(Rect::new(2, 2, 1, 1)) { return fail("clip-damage"); }
    if surface.get_pixel(2, 2) != Ok(color) { return fail("clip-pixel"); }
    if surface.get_pixel(1, 2) != Ok(Rgb::BLACK) { return fail("clip-untouched"); }
    true
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn overlapping_layers_respect_order() -> bool {
    let mut first = match make_target(2, 2) { Ok(b) => b, Err(_) => return fail("order-first-alloc") };
    let mut second = match make_target(2, 2) { Ok(b) => b, Err(_) => return fail("order-second-alloc") };
    let red = Rgb { r: 255, g: 0, b: 0 };
    let green = Rgb { r: 0, g: 255, b: 0 };
    if fill_buffer(&mut first, red).is_err() || fill_buffer(&mut second, green).is_err() { return fail("order-fill"); }
    let mut dst = match make_target(3, 3) { Ok(b) => b, Err(_) => return fail("order-dst-alloc") };
    let layers = [
        Layer { info: first.info(), bytes: first.as_bytes(), src: Rect::new(0, 0, 2, 2), dst_x: 0, dst_y: 0 },
        Layer { info: second.info(), bytes: second.as_bytes(), src: Rect::new(0, 0, 2, 2), dst_x: 1, dst_y: 1 },
    ];
    let mut surface = match dst.as_surface() { Ok(s) => s, Err(_) => return fail("order-surface") };
    let damage = match compose(&mut surface, &layers) { Ok(d) => d, Err(_) => return fail("order-compose") };
    if damage.as_rect() != Some(Rect::new(0, 0, 3, 3)) { return fail("order-damage"); }
    if surface.get_pixel(0, 0) != Ok(red) { return fail("order-first-visible"); }
    if surface.get_pixel(1, 1) != Ok(green) { return fail("order-overlap"); }
    if surface.get_pixel(2, 2) != Ok(green) { return fail("order-second-visible"); }
    true
}

#[allow(dead_code)] // Used by selftest (Task 2 wiring).
fn out_of_bounds_src_handled() -> bool {
    let mut src = match make_target(2, 2) { Ok(b) => b, Err(_) => return fail("oob-src-alloc") };
    let color = Rgb { r: 1, g: 2, b: 3 };
    if fill_buffer(&mut src, color).is_err() { return fail("oob-src-fill"); }
    let mut dst = match make_target(4, 4) { Ok(b) => b, Err(_) => return fail("oob-dst-alloc") };
    // Partially outside source bounds: clipped, no panic.
    let partial = Layer { info: src.info(), bytes: src.as_bytes(), src: Rect::new(1, 1, 5, 5), dst_x: 0, dst_y: 0 };
    // Fully outside source bounds.
    let outside = Layer { info: src.info(), bytes: src.as_bytes(), src: Rect::new(10, 10, 2, 2), dst_x: 0, dst_y: 0 };
    // Destination fully outside target.
    let dst_outside = Layer { info: src.info(), bytes: src.as_bytes(), src: Rect::new(0, 0, 2, 2), dst_x: 10, dst_y: 10 };
    let mut surface = match dst.as_surface() { Ok(s) => s, Err(_) => return fail("oob-surface") };
    let damage = match compose(&mut surface, &[partial, outside, dst_outside]) { Ok(d) => d, Err(_) => return fail("oob-compose") };
    if damage.as_rect() != Some(Rect::new(0, 0, 1, 1)) { return fail("oob-damage"); }
    if surface.get_pixel(0, 0) != Ok(color) { return fail("oob-partial-pixel"); }
    if surface.get_pixel(1, 1) != Ok(Rgb::BLACK) { return fail("oob-clipped"); }
    true
}
