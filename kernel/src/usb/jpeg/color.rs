//! Chroma upsampling and YCbCr-to-RGB24 conversion for baseline JPEG.
//!
//! Each component plane holds MCU-aligned samples. For every output pixel the
//! nearest component sample is selected by the component's sampling ratio
//! relative to the maximum horizontal/vertical sampling factors, which
//! replicates 4:2:2 and 4:2:0 chroma samples across their covered area.

use alloc::vec::Vec;

use super::parser::{Component, JpegDecoder};
use super::RgbFrame;

/// Render decoded component planes into a row-major RGB24 frame.
pub(super) fn render(decoder: &JpegDecoder) -> Result<RgbFrame, &'static str> {
    let width = decoder.width as usize;
    let height = decoder.height as usize;
    let pixel_count = width
        .checked_mul(height)
        .ok_or("JPEG: output pixel count overflow")?;
    let rgb_len = pixel_count
        .checked_mul(3)
        .ok_or("JPEG: output RGB buffer overflow")?;
    let mut pixels = Vec::with_capacity(rgb_len);

    match decoder.components.as_slice() {
        [luma] => {
            for y in 0..height {
                for x in 0..width {
                    let value = sample(luma, x, y, decoder.h_max, decoder.v_max)?;
                    pixels.push(value);
                    pixels.push(value);
                    pixels.push(value);
                }
            }
        }
        [luma, blue_chroma, red_chroma] => {
            for y in 0..height {
                for x in 0..width {
                    let y_value = sample(luma, x, y, decoder.h_max, decoder.v_max)? as i32;
                    let cb = sample(blue_chroma, x, y, decoder.h_max, decoder.v_max)? as i32 - 128;
                    let cr = sample(red_chroma, x, y, decoder.h_max, decoder.v_max)? as i32 - 128;
                    // BT.601 fixed point, matching the YUY2 decoder.
                    let red = clamp_u8(y_value + ((359 * cr) >> 8));
                    let green = clamp_u8(y_value - ((88 * cb) >> 8) - ((183 * cr) >> 8));
                    let blue = clamp_u8(y_value + ((454 * cb) >> 8));
                    pixels.push(red);
                    pixels.push(green);
                    pixels.push(blue);
                }
            }
        }
        _ => return Err("JPEG: unsupported component layout"),
    }

    if pixels.len() != rgb_len {
        return Err("JPEG: output buffer size mismatch");
    }
    Ok(RgbFrame {
        width: decoder.width,
        height: decoder.height,
        pixels,
    })
}

fn sample(
    component: &Component,
    x: usize,
    y: usize,
    h_max: u8,
    v_max: u8,
) -> Result<u8, &'static str> {
    let source_x = x * component.h as usize / h_max as usize;
    let source_y = y * component.v as usize / v_max as usize;
    if source_x >= component.plane_width || source_y >= component.plane_height {
        return Err("JPEG: upsampled coordinate outside component plane");
    }
    let index = source_y
        .checked_mul(component.plane_width)
        .and_then(|value| value.checked_add(source_x))
        .ok_or("JPEG: component sample index overflow")?;
    component
        .plane
        .get(index)
        .copied()
        .ok_or("JPEG: component sample out of bounds")
}

pub(crate) fn clamp_u8(value: i32) -> u8 {
    if value < 0 {
        0
    } else if value > 255 {
        255
    } else {
        value as u8
    }
}
