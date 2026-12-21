//! UVC payload decoding.
//!
//! Detects the negotiated pixel format from the format GUID: uncompressed
//! YUY2 (YUV 4:2:2) is converted directly to RGB24, MJPEG frames are decoded
//! through the baseline JPEG decoder (`usb/jpeg`), and unknown formats stay
//! encoded for raw capture.

use alloc::vec::Vec;

use crate::usb::jpeg::decode_jpeg_for_stream;
use crate::usb::uvc_defs::{UVC_GUID_MJPG, UVC_GUID_YUY2};
pub use crate::usb::jpeg::RgbFrame;

/// Pixel format negotiated through the VideoStreaming format descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UvcPixelFormat {
    /// Uncompressed YUV 4:2:2 (packed as Y0 U Y1 V).
    Yuy2,
    /// Motion JPEG (baseline JPEG), decoded by the `usb/jpeg` decoder.
    Mjpeg,
    /// Unsupported or unrecognized format GUID.
    Unknown,
}

/// Identify the pixel format from the first bytes of a format GUID.
pub fn format_from_guid(guid: &[u8; 16]) -> UvcPixelFormat {
    let fourcc = [guid[0], guid[1], guid[2], guid[3]];
    if fourcc == UVC_GUID_YUY2 {
        UvcPixelFormat::Yuy2
    } else if fourcc == UVC_GUID_MJPG {
        UvcPixelFormat::Mjpeg
    } else {
        UvcPixelFormat::Unknown
    }
}

/// Result of decoding one assembled frame.
#[derive(Debug, Clone)]
pub enum DecodedFrame {
    /// Fully decoded RGB24 image.
    Rgb(RgbFrame),
    /// Frame kept encoded because its format has no decoder.
    Encoded {
        data: Vec<u8>,
    },
}

fn clamp_u8(value: i32) -> u8 {
    if value < 0 {
        0
    } else if value > 255 {
        255
    } else {
        value as u8
    }
}

/// Decode a YUY2 (YUV 4:2:2) buffer into RGB24.
///
/// Each 4-byte group `Y0 U Y1 V` produces two pixels sharing the chroma
/// samples. Coefficients use 8-bit fixed point (BT.601).
pub fn decode_yuy2(data: &[u8], width: u16, height: u16) -> Result<RgbFrame, &'static str> {
    let pixel_count = width as usize * height as usize;
    if pixel_count == 0 {
        return Err("UVC: empty frame dimensions");
    }
    // YUY2 encodes two pixels per 4-byte group, so an odd pixel count can
    // never be satisfied.
    if pixel_count % 2 != 0 {
        return Err("UVC: YUY2 frame needs an even pixel count");
    }
    let needed = pixel_count * 2;
    if data.len() < needed {
        return Err("UVC: YUY2 frame too short");
    }

    let mut pixels = Vec::with_capacity(pixel_count * 3);
    for pair in data[..needed].chunks_exact(4) {
        let y0 = pair[0] as i32;
        let u = pair[1] as i32 - 128;
        let y1 = pair[2] as i32;
        let v = pair[3] as i32 - 128;

        for y in [y0, y1] {
            let r = clamp_u8(y + ((359 * v) >> 8));
            let g = clamp_u8(y - ((88 * u) >> 8) - ((183 * v) >> 8));
            let b = clamp_u8(y + ((454 * u) >> 8));
            pixels.push(r);
            pixels.push(g);
            pixels.push(b);
        }
    }

    Ok(RgbFrame {
        width,
        height,
        pixels,
    })
}

/// Decode one frame according to the negotiated format.
pub fn decode_frame(
    format: UvcPixelFormat,
    data: Vec<u8>,
    width: u16,
    height: u16,
) -> Result<DecodedFrame, &'static str> {
    match format {
        UvcPixelFormat::Yuy2 => Ok(DecodedFrame::Rgb(decode_yuy2(&data, width, height)?)),
        UvcPixelFormat::Mjpeg => {
            let rgb = decode_jpeg_for_stream(&data, width, height)?;
            Ok(DecodedFrame::Rgb(rgb))
        }
        UvcPixelFormat::Unknown => Ok(DecodedFrame::Encoded { data }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_fourcc_formats() {
        let mut guid = [0u8; 16];
        guid[..4].copy_from_slice(&UVC_GUID_YUY2);
        assert_eq!(format_from_guid(&guid), UvcPixelFormat::Yuy2);

        let mut guid = [0u8; 16];
        guid[..4].copy_from_slice(&UVC_GUID_MJPG);
        assert_eq!(format_from_guid(&guid), UvcPixelFormat::Mjpeg);

        assert_eq!(format_from_guid(&[0u8; 16]), UvcPixelFormat::Unknown);
    }

    #[test]
    fn decodes_neutral_yuy2_to_grey() {
        // 2x1 frame, neutral chroma: output is exact grey.
        let data = [128u8, 128, 128, 128];
        let frame = match decode_yuy2(&data, 2, 1) {
            Ok(frame) => frame,
            Err(e) => panic!("decode failed: {e}"),
        };
        assert_eq!(frame.pixels.as_slice(), [128u8, 128, 128, 128, 128, 128]);
    }

    #[test]
    fn rejects_short_yuy2_buffer() {
        assert!(decode_yuy2(&[0u8; 3], 2, 1).is_err());
    }

    #[test]
    fn rejects_odd_pixel_count() {
        // 1x1 cannot be represented by YUY2 pairs.
        assert!(decode_yuy2(&[0u8; 2], 1, 1).is_err());
    }
}
