//! Minimal 24-bit BMP encoder for captured RGB frames.
//!
//! Produces an uncompressed `BITMAPINFOHEADER` file with bottom-up BGR rows
//! padded to a 4-byte boundary, readable by common image viewers without any
//! external dependency.

use alloc::vec::Vec;

/// `BITMAPFILEHEADER` size in bytes.
const BMP_FILE_HEADER_LEN: usize = 14;
/// `BITMAPINFOHEADER` size in bytes.
const BMP_INFO_HEADER_LEN: usize = 40;
/// Offset where pixel rows begin.
const BMP_PIXEL_OFFSET: usize = BMP_FILE_HEADER_LEN + BMP_INFO_HEADER_LEN;
/// 72 DPI expressed in pixels per metre.
const BMP_PIXELS_PER_METER: i32 = 2835;

/// Encode a row-major RGB24 buffer as an uncompressed 24-bit BMP file.
pub fn encode_bmp24(width: u16, height: u16, rgb: &[u8]) -> Result<Vec<u8>, &'static str> {
    if width == 0 || height == 0 {
        return Err("BMP: empty frame dimensions");
    }

    let width = width as usize;
    let height = height as usize;
    let rgb_len = width
        .checked_mul(height)
        .and_then(|count| count.checked_mul(3))
        .ok_or("BMP: frame dimensions overflow")?;
    if rgb.len() < rgb_len {
        return Err("BMP: RGB buffer too short");
    }

    // Each row holds `width * 3` bytes and is zero-padded to a 4-byte boundary.
    let stride = (width * 3 + 3) & !3;
    let image_size = stride
        .checked_mul(height)
        .ok_or("BMP: frame dimensions overflow")?;
    let total = BMP_PIXEL_OFFSET
        .checked_add(image_size)
        .ok_or("BMP: frame dimensions overflow")?;
    if total > u32::MAX as usize {
        return Err("BMP: frame exceeds 4 GiB file limit");
    }

    let mut out = Vec::with_capacity(total);

    // BITMAPFILEHEADER (14 bytes, little-endian).
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // bfReserved1/2
    out.extend_from_slice(&(BMP_PIXEL_OFFSET as u32).to_le_bytes());

    // BITMAPINFOHEADER (40 bytes, little-endian).
    out.extend_from_slice(&(BMP_INFO_HEADER_LEN as u32).to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    // Positive height selects bottom-up row order, which every BMP reader
    // supports.
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB, uncompressed
    out.extend_from_slice(&(image_size as u32).to_le_bytes());
    out.extend_from_slice(&BMP_PIXELS_PER_METER.to_le_bytes());
    out.extend_from_slice(&BMP_PIXELS_PER_METER.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // BMP stores BGR triples, bottom row first.
    for row_index in (0..height).rev() {
        let row_start = row_index * width * 3;
        let row = &rgb[row_start..row_start + width * 3];
        for pixel in row.as_chunks::<3>().0 {
            out.push(pixel[2]);
            out.push(pixel[1]);
            out.push(pixel[0]);
        }
        out.resize(out.len() + (stride - width * 3), 0);
    }

    Ok(out)
}
