//! USB Video Class (UVC) descriptor parsing.
//!
//! Parses VideoControl and VideoStreaming interfaces from USB device
//! configuration descriptors during enumeration.
//!
//! This module does NOT implement isochronous transfer or video decoding yet.
//! It only provides descriptor parsing as a foundation for future UVC support.

use alloc::vec::Vec;

use crate::usb::uvc_defs::*;
use crate::usb::uvc_descriptor::*;

// ---------------------------------------------------------------------------
// Parsing Functions
// ---------------------------------------------------------------------------

/// Parse a UVC VideoControl interface from raw configuration descriptor bytes.
///
/// `buf` is the full configuration descriptor; `offset` points to the start
/// of the VideoControl interface descriptor block.
pub fn parse_video_control_interface(
    buf: &[u8],
    offset: &mut usize,
    interface_number: u8,
) -> Result<UvcVideoControlInfo, &'static str> {
    if *offset + 7 > buf.len() {
        return Err("UVC: VC interface too short");
    }

    let b_length = buf[*offset];
    let b_descriptor_type = buf[*offset + 1];

    if b_descriptor_type != 0x04 {
        return Err("UVC: expected interface descriptor");
    }

    let b_interface_class = buf[*offset + 5];
    if b_interface_class != UVC_CLASS_VIDEO {
        return Err("UVC: not a video class interface");
    }

    let b_interface_subclass = buf[*offset + 6];
    if b_interface_subclass != uvc_subclass::VIDEO_CONTROL {
        return Err("UVC: not a VideoControl interface");
    }

    *offset += b_length as usize;

    let mut bcd_uvc = 0u16;
    let mut total_length = 0u16;
    let mut clock_frequency = 0u32;
    let mut input_terminals: Vec<u8> = Vec::new();
    let mut output_terminals: Vec<u8> = Vec::new();

    // Parse class-specific descriptors until the next interface descriptor.
    while *offset + 3 < buf.len() {
        let b_length = buf[*offset];
        let b_descriptor_type = buf[*offset + 1];
        let b_descriptor_subtype = buf[*offset + 2];

        // Stop at next standard interface descriptor.
        if b_descriptor_type == 0x04 {
            break;
        }

        if b_descriptor_type != 0x24 {
            // Not a class-specific interface descriptor; skip by b_length.
            if b_length == 0 {
                break;
            }
            *offset += b_length as usize;
            continue;
        }

        match b_descriptor_subtype {
            uvc_descriptor_subtype::VC_HEADER => {
                if *offset + 12 > buf.len() {
                    return Err("UVC: VC header too short");
                }
                bcd_uvc = u16::from_le_bytes([buf[*offset + 3], buf[*offset + 4]]);
                total_length = u16::from_le_bytes([buf[*offset + 5], buf[*offset + 6]]);
                clock_frequency = u32::from_le_bytes([
                    buf[*offset + 7],
                    buf[*offset + 8],
                    buf[*offset + 9],
                    buf[*offset + 10],
                ]);
                let b_in_collection = buf[*offset + 11];
                *offset += b_length as usize;

                // Skip interface numbers (b_in_collection entries).
                if *offset + b_in_collection as usize > buf.len() {
                    return Err("UVC: VC interface collection too short");
                }
                *offset += b_in_collection as usize;
            }
            uvc_descriptor_subtype::VC_INPUT_TERMINAL => {
                if *offset + 12 > buf.len() {
                    return Err("UVC: VC input terminal too short");
                }
                let b_terminal_id = buf[*offset + 3];
                input_terminals.push(b_terminal_id);
                *offset += b_length as usize;
            }
            uvc_descriptor_subtype::VC_OUTPUT_TERMINAL => {
                if *offset + 12 > buf.len() {
                    return Err("UVC: VC output terminal too short");
                }
                let b_terminal_id = buf[*offset + 3];
                output_terminals.push(b_terminal_id);
                *offset += b_length as usize;
            }
            _ => {
                // Unknown class-specific descriptor; skip by b_length.
                if b_length == 0 {
                    break;
                }
                *offset += b_length as usize;
            }
        }
    }

    Ok(UvcVideoControlInfo {
        interface_number,
        bcd_uvc,
        total_length,
        clock_frequency,
        input_terminals,
        output_terminals,
    })
}

/// Parse a UVC VideoStreaming interface from raw configuration descriptor bytes.
///
/// `buf` is the full configuration descriptor; `offset` points to the start
/// of the VideoStreaming interface descriptor block.
pub fn parse_video_streaming_interface(
    buf: &[u8],
    offset: &mut usize,
    interface_number: u8,
) -> Result<UvcVideoStreamingInfo, &'static str> {
    if *offset + 7 > buf.len() {
        return Err("UVC: VS interface too short");
    }

    let b_length = buf[*offset];
    let b_descriptor_type = buf[*offset + 1];

    if b_descriptor_type != 0x04 {
        return Err("UVC: expected interface descriptor");
    }

    let b_interface_class = buf[*offset + 5];
    if b_interface_class != UVC_CLASS_VIDEO {
        return Err("UVC: not a video class interface");
    }

    let b_interface_subclass = buf[*offset + 6];
    if b_interface_subclass != uvc_subclass::VIDEO_STREAMING {
        return Err("UVC: not a VideoStreaming interface");
    }

    *offset += b_length as usize;

    let mut endpoint_address = 0u8;
    let mut formats: Vec<UvcVideoFormat> = Vec::new();

    while *offset + 3 < buf.len() {
        let b_length = buf[*offset];
        let b_descriptor_type = buf[*offset + 1];
        let b_descriptor_subtype = buf[*offset + 2];

        if b_descriptor_type == 0x04 {
            break;
        }

        if b_descriptor_type != 0x24 {
            if b_length == 0 {
                break;
            }
            *offset += b_length as usize;
            continue;
        }

        match b_descriptor_subtype {
            uvc_descriptor_subtype::VS_INPUT_HEADER => {
                if *offset + 13 > buf.len() {
                    return Err("UVC: VS input header too short");
                }
                endpoint_address = buf[*offset + 6];
                *offset += b_length as usize;
            }
            uvc_descriptor_subtype::VS_FORMAT_UNCOMPRESSED
            | uvc_descriptor_subtype::VS_FORMAT_MJPEG => {
                if *offset + 27 > buf.len() {
                    return Err("UVC: VS format too short");
                }
                let b_format_index = buf[*offset + 3];
                let b_num_frame_descriptors = buf[*offset + 4];
                let mut guid = [0u8; 16];
                guid.copy_from_slice(&buf[*offset + 5..*offset + 21]);
                let b_bits_per_pixel = buf[*offset + 21];
                let b_default_frame_index = buf[*offset + 22];

                *offset += b_length as usize;

                // Parse frame descriptors.
                let mut frames: Vec<UvcVideoFrame> = Vec::new();
                for _ in 0..b_num_frame_descriptors {
                    if *offset + 26 > buf.len() {
                        break;
                    }
                    let b_frame_index = buf[*offset + 3];
                    let w_width = u16::from_le_bytes([buf[*offset + 5], buf[*offset + 6]]);
                    let w_height = u16::from_le_bytes([buf[*offset + 7], buf[*offset + 8]]);
                    let dw_default_frame_interval = u32::from_le_bytes([
                        buf[*offset + 14],
                        buf[*offset + 15],
                        buf[*offset + 16],
                        buf[*offset + 17],
                    ]);
                    let b_frame_interval_type = buf[*offset + 18];
                    *offset += b_length as usize;

                    frames.push(UvcVideoFrame {
                        frame_index: b_frame_index,
                        width: w_width,
                        height: w_height,
                        default_frame_interval: dw_default_frame_interval,
                    });

                    // Skip remaining frame interval entries.
                    for _ in 0..b_frame_interval_type.saturating_sub(1) {
                        if *offset + 4 > buf.len() {
                            break;
                        }
                        *offset += 4;
                    }
                }

                formats.push(UvcVideoFormat {
                    format_index: b_format_index,
                    guid,
                    bits_per_pixel: b_bits_per_pixel,
                    frames,
                });
            }
            _ => {
                if b_length == 0 {
                    break;
                }
                *offset += b_length as usize;
            }
        }
    }

    Ok(UvcVideoStreamingInfo {
        interface_number,
        endpoint_address,
        formats,
    })
}

/// Parse complete UVC information from a configuration descriptor.
///
/// `buf` is the full configuration descriptor bytes starting at the
/// configuration descriptor itself.
pub fn parse_uvc_configuration(buf: &[u8]) -> Result<UvcDeviceInfo, &'static str> {
    if buf.len() < 9 {
        return Err("UVC: configuration descriptor too short");
    }

    let b_num_interfaces = buf[4];
    let mut offset = 9;
    let mut video_control: Option<UvcVideoControlInfo> = None;
    let mut video_streaming: Option<UvcVideoStreamingInfo> = None;

    for _ in 0..b_num_interfaces {
        if offset + 7 > buf.len() {
            break;
        }
        let b_length = buf[offset];
        let b_descriptor_type = buf[offset + 1];

        if b_descriptor_type != 0x04 {
            if b_length == 0 {
                break;
            }
            offset += b_length as usize;
            continue;
        }

        let b_interface_class = buf[offset + 5];
        let b_interface_subclass = buf[offset + 6];
        let b_interface_number = buf[offset + 2];

        if b_interface_class == UVC_CLASS_VIDEO {
            match b_interface_subclass {
                uvc_subclass::VIDEO_CONTROL => {
                    let info =
                        parse_video_control_interface(buf, &mut offset, b_interface_number)?;
                    video_control = Some(info);
                }
                uvc_subclass::VIDEO_STREAMING => {
                    let info =
                        parse_video_streaming_interface(buf, &mut offset, b_interface_number)?;
                    video_streaming = Some(info);
                }
                _ => {
                    if b_length == 0 {
                        break;
                    }
                    offset += b_length as usize;
                }
            }
        } else {
            if b_length == 0 {
                break;
            }
            offset += b_length as usize;
        }
    }

    Ok(UvcDeviceInfo {
        video_control,
        video_streaming,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_minimal_vc_header() {
        // Minimal VC interface + header descriptor (no terminals).
        let mut buf: Vec<u8> = Vec::new();
        // Interface descriptor (9 bytes).
        buf.extend_from_slice(&[
            0x09, // bLength
            0x04, // bDescriptorType (Interface)
            0x00, // bInterfaceNumber
            0x00, // bAlternateSetting
            0x00, // bNumEndpoints
            UVC_CLASS_VIDEO, // bInterfaceClass
            uvc_subclass::VIDEO_CONTROL, // bInterfaceSubClass
            0x00, // bInterfaceProtocol
            0x00, // iInterface
        ]);
        // VC Header descriptor (12 bytes).
        buf.extend_from_slice(&[
            0x0D, // bLength
            0x24, // bDescriptorType (CS_INTERFACE)
            0x01, // bDescriptorSubtype (VC_HEADER)
            0x10, 0x01, // bcdUVC 1.10
            0x3D, 0x00, // wTotalLength (61)
            0x80, 0x2E, 0x00, 0x00, // dwClockFrequency (12000000)
            0x01, // bInCollection
            0x01, // baInterfaceNr(0)
        ]);
        // Padding to satisfy parser (interface descriptor terminator handled by b_length).
        buf.push(0x00);

        let mut offset = 9;
        let result = parse_video_control_interface(&buf, &mut offset, 0);
        match result {
            Ok(info) => {
                assert_eq!(info.interface_number, 0);
                assert_eq!(info.bcd_uvc, 0x0110);
                assert_eq!(info.clock_frequency, 12_000_000);
                assert_eq!(info.input_terminals.len(), 0);
                assert_eq!(info.output_terminals.len(), 0);
            }
            Err(e) => panic!("parse failed: {e}"),
        }
    }

    #[test]
    fn parse_minimal_vs_header() {
        // VS interface + input header descriptor (no formats).
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(&[
            0x09, 0x04, // Interface header
            0x01, 0x00, 0x00, // bInterfaceNumber=1, alt=0, eps=0
            UVC_CLASS_VIDEO, // bInterfaceClass
            uvc_subclass::VIDEO_STREAMING, // bInterfaceSubClass
            0x00, 0x00, // bInterfaceProtocol, iInterface
        ]);
        // VS Input Header descriptor (13 bytes).
        buf.extend_from_slice(&[
            0x0D, // bLength
            0x24, // bDescriptorType (CS_INTERFACE)
            0x01, // bDescriptorSubtype (VS_INPUT_HEADER)
            0x01, // bNumFormats
            0x2A, 0x00, // wTotalLength (42)
            0x81, // bEndpointAddress
            0x00, // bmInfo
            0x01, // bEndpointLink
            0x01, // bLockDelayUnits
            0x10, 0x00, // wLockDelay (16)
        ]);

        let mut offset = 9;
        let result = parse_video_streaming_interface(&buf, &mut offset, 1);
        match result {
            Ok(info) => {
                assert_eq!(info.interface_number, 1);
                assert_eq!(info.endpoint_address, 0x81);
                assert_eq!(info.formats.len(), 0);
            }
            Err(e) => panic!("parse failed: {e}"),
        }
    }
}
