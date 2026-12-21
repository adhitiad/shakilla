//! Boot-time self test for the baseline JPEG/MJPEG decoder.
//!
//! The fixtures in [`super::jpeg_selftest_data`] are real encoder output
//! (libjpeg via Pillow), so a passing run proves the decoder handles
//! conforming MJPEG bitstreams: Huffman decode, dequantization, 8x8 IDCT,
//! chroma upsampling (4:4:4, 4:2:2, 4:2:0), grayscale and RGB24 conversion.
//! Progressive and malformed streams must be rejected.

use alloc::vec::Vec;

use crate::usb::jpeg::decode_jpeg_for_stream;
use crate::usb::jpeg::RgbFrame;
use crate::usb::jpeg_selftest_data::{
    FIX_GRAY8, FIX_PROG, FIX_QUAD_420, FIX_QUAD_422, FIX_QUAD_444,
};
use crate::usb::jpeg::decode_jpeg;
use crate::usb::uvc_decoder::{decode_frame, DecodedFrame, UvcPixelFormat};

/// Per-channel tolerance accepted between a decoded pixel and the reference
/// colour. JPEG is lossy, but solid quadrants and a light-quantisation
/// gradient land well inside this margin.
const COLOUR_TOLERANCE: u8 = 24;
/// Tighter tolerance for the grayscale gradient fixture.
const GRAY_TOLERANCE: u8 = 10;

/// Run every JPEG decoder check.
pub fn check_mjpeg_decode() -> Result<(), &'static str> {
    check_quadrant_frame(&decode_jpeg(&FIX_QUAD_444)?)?;
    check_quadrant_frame(&decode_jpeg(&FIX_QUAD_422)?)?;
    check_quadrant_frame(&decode_jpeg(&FIX_QUAD_420)?)?;
    check_grayscale()?;
    check_rejections()?;
    check_decode_frame_integration()?;
    Ok(())
}

/// The four solid quadrants must decode to their source colours at the
/// quadrant centres, far from any chroma-subsampling boundary.
fn check_quadrant_frame(frame: &RgbFrame) -> Result<(), &'static str> {
    if frame.width != 16 || frame.height != 16 {
        return Err("jpeg self-test: quadrant fixture decoded to wrong size");
    }
    if frame.pixels.len() != 16 * 16 * 3 {
        return Err("jpeg self-test: quadrant fixture pixel count mismatch");
    }
    expect_pixel_near(frame, 4, 4, [220, 30, 30], COLOUR_TOLERANCE)?; // red
    expect_pixel_near(frame, 12, 4, [30, 200, 40], COLOUR_TOLERANCE)?; // green
    expect_pixel_near(frame, 4, 12, [30, 50, 220], COLOUR_TOLERANCE)?; // blue
    expect_pixel_near(frame, 12, 12, [235, 235, 235], COLOUR_TOLERANCE)?; // white
    Ok(())
}

/// The grayscale gradient `pixel(x, y) = (x*16 + y*16) % 256` must map to
/// equal RGB triples within tolerance.
fn check_grayscale() -> Result<(), &'static str> {
    let frame = decode_jpeg(&FIX_GRAY8)?;
    if frame.width != 8 || frame.height != 8 {
        return Err("jpeg self-test: grayscale fixture decoded to wrong size");
    }
    expect_pixel_near(&frame, 0, 0, [0, 0, 0], GRAY_TOLERANCE)?;
    expect_pixel_near(&frame, 7, 0, [112, 112, 112], GRAY_TOLERANCE)?;
    expect_pixel_near(&frame, 0, 7, [112, 112, 112], GRAY_TOLERANCE)?;
    expect_pixel_near(&frame, 7, 7, [224, 224, 224], GRAY_TOLERANCE)?;
    expect_pixel_near(&frame, 4, 4, [128, 128, 128], GRAY_TOLERANCE)?;
    Ok(())
}

/// Non-baseline and malformed inputs must be rejected, and the stream
/// dimension guard must accept a match and reject a mismatch.
fn check_rejections() -> Result<(), &'static str> {
    if decode_jpeg(&FIX_PROG).is_ok() {
        return Err("jpeg self-test: progressive JPEG was not rejected");
    }
    if decode_jpeg_for_stream(&FIX_QUAD_420, 32, 32).is_ok() {
        return Err("jpeg self-test: wrong stream dimensions were accepted");
    }
    if decode_jpeg_for_stream(&FIX_QUAD_420, 16, 16).is_err() {
        return Err("jpeg self-test: matching stream dimensions were rejected");
    }
    if decode_jpeg(&FIX_QUAD_420[..16]).is_ok() {
        return Err("jpeg self-test: truncated JPEG was accepted");
    }
    if decode_jpeg(b"not a jpeg at all").is_ok() {
        return Err("jpeg self-test: non-JPEG data was accepted");
    }
    Ok(())
}

/// The MJPEG arm of [`decode_frame`] (the exact call the UVC stream consumer
/// makes) must produce a decoded RGB frame, not an encoded passthrough.
fn check_decode_frame_integration() -> Result<(), &'static str> {
    let data: Vec<u8> = FIX_QUAD_420.to_vec();
    match decode_frame(UvcPixelFormat::Mjpeg, data, 16, 16)? {
        DecodedFrame::Rgb(frame) => check_quadrant_frame(&frame),
        DecodedFrame::Encoded { .. } => {
            Err("jpeg self-test: MJPEG frame was not decoded to RGB")
        }
    }
}

fn expect_pixel_near(
    frame: &RgbFrame,
    x: usize,
    y: usize,
    expected: [u8; 3],
    tolerance: u8,
) -> Result<(), &'static str> {
    let actual = pixel_at(frame, x, y)?;
    for channel in 0..3 {
        let diff = actual[channel].abs_diff(expected[channel]);
        if diff > tolerance {
            return Err("jpeg self-test: decoded pixel colour mismatch");
        }
    }
    Ok(())
}

fn pixel_at(frame: &RgbFrame, x: usize, y: usize) -> Result<[u8; 3], &'static str> {
    if x >= frame.width as usize || y >= frame.height as usize {
        return Err("jpeg self-test: pixel coordinate out of range");
    }
    let start = y
        .checked_mul(frame.width as usize)
        .and_then(|value| value.checked_add(x))
        .and_then(|value| value.checked_mul(3))
        .ok_or("jpeg self-test: pixel index overflow")?;
    let end = start
        .checked_add(3)
        .ok_or("jpeg self-test: pixel index overflow")?;
    let slice = frame
        .pixels
        .get(start..end)
        .ok_or("jpeg self-test: pixel buffer too short")?;
    Ok([slice[0], slice[1], slice[2]])
}
