//! Minimal baseline JPEG decoder for UVC MJPEG frames.
//!
//! Supports baseline sequential DCT (SOF0), 8-bit precision, grayscale or
//! three-component YCbCr images, Huffman/quantization tables from the frame
//! or the standard Annex K defaults, restart intervals, dequantization,
//! integer IDCT, nearest-neighbor chroma upsampling and RGB24 conversion.
//! Progressive, arithmetic, 12-bit, CMYK and multi-scan JPEG streams are
//! rejected with a descriptive error.

use alloc::vec::Vec;

mod bitreader;
pub(crate) mod color;
mod idct;
mod parser;
mod scan;
mod tables;

/// Maximum decoded image size accepted by the JPEG decoder.
const MAX_PIXELS: usize = 4 * 1024 * 1024;

/// Zig-zag sequence index to natural row-major coefficient index.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
    20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// One decoded RGB24 frame.
#[derive(Debug, Clone)]
pub struct RgbFrame {
    pub width: u16,
    pub height: u16,
    /// RGB triples, row-major, 3 bytes per pixel.
    pub pixels: Vec<u8>,
}

/// Decode a baseline JPEG frame into RGB24.
pub fn decode_jpeg(data: &[u8]) -> Result<RgbFrame, &'static str> {
    parser::decode(data, None)
}

/// Decode a baseline JPEG frame and require its SOF dimensions to match the
/// negotiated UVC stream size.
pub fn decode_jpeg_for_stream(
    data: &[u8],
    width: u16,
    height: u16,
) -> Result<RgbFrame, &'static str> {
    if width == 0 || height == 0 {
        return Err("JPEG: invalid negotiated stream dimensions");
    }
    parser::decode(data, Some((width, height)))
}
