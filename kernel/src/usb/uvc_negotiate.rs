//! UVC VideoStreaming format negotiation (VS_PROBE_CONTROL / VS_COMMIT_CONTROL).
//!
//! Negotiates a format and frame from the advertised VideoStreaming
//! descriptors: the host proposes the first advertised format/frame through
//! VS_PROBE_CONTROL, reads the device's adjusted answer with GET_CUR, then
//! commits the exact answer through VS_COMMIT_CONTROL.
//!
//! Reference: USB Video Class Specification 1.5, sections 4.3.1.1 and 4.3.1.2.

use crate::usb::usb_device::usb_control_transfer;
use crate::usb::uvc_decoder::{format_from_guid, UvcPixelFormat};
use crate::usb::uvc_defs::{uvc_request, uvc_vs_control_selector};
use crate::usb::uvc_descriptor::UvcVideoStreamingInfo;

/// Probe/commit control payload size for UVC 1.0 devices.
pub const PROBE_CONTROL_UVC10_LEN: usize = 26;
/// Probe/commit control payload size for UVC 1.1 through 1.4 devices.
pub const PROBE_CONTROL_UVC11_LEN: usize = 34;
/// Probe/commit control payload size for UVC 1.5 and newer devices.
/// Bytes 34..48 are UVC 1.5 extensions that this driver does not use; they are
/// zeroed on SET_CUR and ignored on GET_CUR, matching the base UVC 1.1 fields.
pub const PROBE_CONTROL_UVC15_LEN: usize = 48;

/// Class-specific interface request types used by UVC control transfers.
const CLASS_INTERFACE_OUT: u8 = 0x21;
const CLASS_INTERFACE_IN: u8 = 0xA1;

/// Probe/commit control payload from VS_PROBE_CONTROL / VS_COMMIT_CONTROL.
///
/// The base fields through `b_max_version` match the 26-byte UVC 1.0 and
/// 34-byte UVC 1.1-1.4 layouts. UVC 1.5 uses a 48-byte transfer: its extra
/// fields after `b_max_version` are zeroed on SET_CUR and ignored on GET_CUR.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UvcStreamControl {
    pub bm_hint: u16,
    pub b_format_index: u8,
    pub b_frame_index: u8,
    pub dw_frame_interval: u32,
    pub w_key_frame_rate: u16,
    pub w_p_frame_rate: u16,
    pub w_comp_quality: u16,
    pub w_comp_window_size: u16,
    pub w_delay: u16,
    pub dw_max_video_frame_size: u32,
    pub dw_max_payload_transfer_size: u32,
    pub dw_clock_frequency: u32,
    pub bm_framing_info: u8,
    pub b_preferred_version: u8,
    pub b_min_version: u8,
    pub b_max_version: u8,
}

/// Result of a successful probe/commit negotiation resolved against the
/// device's advertised descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegotiatedStream {
    pub format_index: u8,
    pub frame_index: u8,
    pub frame_interval: u32,
    pub width: u16,
    pub height: u16,
    pub format: UvcPixelFormat,
    pub max_video_frame_size: u32,
    pub max_payload_transfer_size: u32,
}

/// Control payload size selected from the VideoControl `bcdUVC` version.
pub fn probe_control_size(bcd_uvc: u16) -> usize {
    if bcd_uvc >= 0x0150 {
        PROBE_CONTROL_UVC15_LEN
    } else if bcd_uvc >= 0x0110 {
        PROBE_CONTROL_UVC11_LEN
    } else {
        PROBE_CONTROL_UVC10_LEN
    }
}

fn is_valid_control_len(len: usize) -> bool {
    len == PROBE_CONTROL_UVC10_LEN
        || len == PROBE_CONTROL_UVC11_LEN
        || len == PROBE_CONTROL_UVC15_LEN
}

fn read_u16_le(buf: &[u8], offset: usize) -> Result<u16, &'static str> {
    let end = offset
        .checked_add(2)
        .ok_or("UVC: probe control offset overflow")?;
    let slice = buf
        .get(offset..end)
        .ok_or("UVC: probe control buffer too short")?;
    let bytes: [u8; 2] = slice
        .try_into()
        .map_err(|_| "UVC: probe control buffer too short")?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32_le(buf: &[u8], offset: usize) -> Result<u32, &'static str> {
    let end = offset
        .checked_add(4)
        .ok_or("UVC: probe control offset overflow")?;
    let slice = buf
        .get(offset..end)
        .ok_or("UVC: probe control buffer too short")?;
    let bytes: [u8; 4] = slice
        .try_into()
        .map_err(|_| "UVC: probe control buffer too short")?;
    Ok(u32::from_le_bytes(bytes))
}

fn write_u16_le(buf: &mut [u8], offset: usize, value: u16) -> Result<(), &'static str> {
    let end = offset
        .checked_add(2)
        .ok_or("UVC: probe control offset overflow")?;
    let slice = buf
        .get_mut(offset..end)
        .ok_or("UVC: probe control buffer too short")?;
    slice.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn write_u32_le(buf: &mut [u8], offset: usize, value: u32) -> Result<(), &'static str> {
    let end = offset
        .checked_add(4)
        .ok_or("UVC: probe control offset overflow")?;
    let slice = buf
        .get_mut(offset..end)
        .ok_or("UVC: probe control buffer too short")?;
    slice.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Encode a probe/commit control into a 26-byte (UVC 1.0), 34-byte
/// (UVC 1.1-1.4) or 48-byte (UVC 1.5+) little-endian buffer. UVC 1.5
/// extension bytes are zeroed.
pub fn encode_probe_control(
    control: &UvcStreamControl,
    buf: &mut [u8],
) -> Result<(), &'static str> {
    let len = buf.len();
    if !is_valid_control_len(len) {
        return Err("UVC: invalid probe control buffer size");
    }

    write_u16_le(buf, 0, control.bm_hint)?;
    buf[2] = control.b_format_index;
    buf[3] = control.b_frame_index;
    write_u32_le(buf, 4, control.dw_frame_interval)?;
    write_u16_le(buf, 8, control.w_key_frame_rate)?;
    write_u16_le(buf, 10, control.w_p_frame_rate)?;
    write_u16_le(buf, 12, control.w_comp_quality)?;
    write_u16_le(buf, 14, control.w_comp_window_size)?;
    write_u16_le(buf, 16, control.w_delay)?;
    write_u32_le(buf, 18, control.dw_max_video_frame_size)?;
    write_u32_le(buf, 22, control.dw_max_payload_transfer_size)?;

    if len >= PROBE_CONTROL_UVC11_LEN {
        write_u32_le(buf, 26, control.dw_clock_frequency)?;
        buf[30] = control.bm_framing_info;
        buf[31] = control.b_preferred_version;
        buf[32] = control.b_min_version;
        buf[33] = control.b_max_version;
    }
    if len == PROBE_CONTROL_UVC15_LEN {
        for byte in &mut buf[PROBE_CONTROL_UVC11_LEN..] {
            *byte = 0;
        }
    }
    Ok(())
}

/// Decode a 26-byte (UVC 1.0), 34-byte (UVC 1.1-1.4) or 48-byte (UVC 1.5+)
/// little-endian probe/commit control. Fields outside the supplied layout
/// default to zero.
pub fn decode_probe_control(buf: &[u8]) -> Result<UvcStreamControl, &'static str> {
    let len = buf.len();
    if !is_valid_control_len(len) {
        return Err("UVC: invalid probe control buffer size");
    }

    let mut control = UvcStreamControl {
        bm_hint: read_u16_le(buf, 0)?,
        b_format_index: buf[2],
        b_frame_index: buf[3],
        dw_frame_interval: read_u32_le(buf, 4)?,
        w_key_frame_rate: read_u16_le(buf, 8)?,
        w_p_frame_rate: read_u16_le(buf, 10)?,
        w_comp_quality: read_u16_le(buf, 12)?,
        w_comp_window_size: read_u16_le(buf, 14)?,
        w_delay: read_u16_le(buf, 16)?,
        dw_max_video_frame_size: read_u32_le(buf, 18)?,
        dw_max_payload_transfer_size: read_u32_le(buf, 22)?,
        ..UvcStreamControl::default()
    };

    if len >= PROBE_CONTROL_UVC11_LEN {
        control.dw_clock_frequency = read_u32_le(buf, 26)?;
        control.bm_framing_info = buf[30];
        control.b_preferred_version = buf[31];
        control.b_min_version = buf[32];
        control.b_max_version = buf[33];
    }
    Ok(control)
}

/// Build the initial probe request for the first advertised format, frame and
/// its default frame interval.
pub fn first_stream_request(
    video_streaming: &UvcVideoStreamingInfo,
) -> Result<UvcStreamControl, &'static str> {
    let format = video_streaming
        .formats
        .first()
        .ok_or("UVC: no VideoStreaming formats advertised")?;
    let frame = format
        .frames
        .first()
        .ok_or("UVC: no VideoStreaming frames advertised")?;
    if format.format_index == 0 || frame.frame_index == 0 {
        return Err("UVC: invalid VideoStreaming descriptor index");
    }
    if frame.default_frame_interval == 0 {
        return Err("UVC: VideoStreaming frame has zero default interval");
    }

    Ok(UvcStreamControl {
        b_format_index: format.format_index,
        b_frame_index: frame.frame_index,
        dw_frame_interval: frame.default_frame_interval,
        ..UvcStreamControl::default()
    })
}

/// Validate a device's probe answer against the advertised formats/frames.
///
/// The answer may select a different advertised format/frame/interval than
/// requested; those are exactly the values the device committed to.
pub fn resolve_negotiated(
    video_streaming: &UvcVideoStreamingInfo,
    response: &UvcStreamControl,
) -> Result<NegotiatedStream, &'static str> {
    let format = video_streaming
        .formats
        .iter()
        .find(|format| format.format_index == response.b_format_index)
        .ok_or("UVC: probe returned unknown format index")?;
    let frame = format
        .frames
        .iter()
        .find(|frame| frame.frame_index == response.b_frame_index)
        .ok_or("UVC: probe returned unknown frame index")?;
    if frame.width == 0 || frame.height == 0 {
        return Err("UVC: probe selected empty frame dimensions");
    }
    if response.dw_frame_interval == 0 {
        return Err("UVC: probe returned zero frame interval");
    }
    if response.dw_max_video_frame_size == 0 {
        return Err("UVC: probe returned zero max video frame size");
    }
    if response.dw_max_payload_transfer_size == 0 {
        return Err("UVC: probe returned zero max payload transfer size");
    }

    Ok(NegotiatedStream {
        format_index: response.b_format_index,
        frame_index: response.b_frame_index,
        frame_interval: response.dw_frame_interval,
        width: frame.width,
        height: frame.height,
        format: format_from_guid(&format.guid),
        max_video_frame_size: response.dw_max_video_frame_size,
        max_payload_transfer_size: response.dw_max_payload_transfer_size,
    })
}

/// Run the VS_PROBE_CONTROL SET_CUR/GET_CUR and VS_COMMIT_CONTROL SET_CUR
/// sequence using `transfer(request, selector, data)`.
///
/// `request` is a UVC class request such as `uvc_request::GET_CUR`; its bit 7
/// selects the direction. The device's probe answer is returned and is the
/// exact payload committed through VS_COMMIT_CONTROL.
pub fn negotiate_control_with<F>(
    control_len: usize,
    desired: UvcStreamControl,
    mut transfer: F,
) -> Result<UvcStreamControl, &'static str>
where
    F: FnMut(u8, u8, &mut [u8]) -> Result<(), &'static str>,
{
    if !is_valid_control_len(control_len) {
        return Err("UVC: unsupported probe control size");
    }

    let mut probe_buf = [0u8; PROBE_CONTROL_UVC15_LEN];
    encode_probe_control(&desired, &mut probe_buf[..control_len])?;
    transfer(
        uvc_request::SET_CUR,
        uvc_vs_control_selector::VS_PROBE_CONTROL,
        &mut probe_buf[..control_len],
    )?;

    let mut response_buf = [0u8; PROBE_CONTROL_UVC15_LEN];
    transfer(
        uvc_request::GET_CUR,
        uvc_vs_control_selector::VS_PROBE_CONTROL,
        &mut response_buf[..control_len],
    )?;
    let response = decode_probe_control(&response_buf[..control_len])?;

    let mut commit_buf = [0u8; PROBE_CONTROL_UVC15_LEN];
    encode_probe_control(&response, &mut commit_buf[..control_len])?;
    transfer(
        uvc_request::SET_CUR,
        uvc_vs_control_selector::VS_COMMIT_CONTROL,
        &mut commit_buf[..control_len],
    )?;

    Ok(response)
}

/// Negotiate the VideoStreaming format on a real device control endpoint.
pub fn negotiate_stream_control(
    device_address: u8,
    interface: u8,
    control_len: usize,
    desired: UvcStreamControl,
) -> Result<UvcStreamControl, &'static str> {
    negotiate_control_with(control_len, desired, |request, selector, data| {
        let request_type = if request & 0x80 != 0 {
            CLASS_INTERFACE_IN
        } else {
            CLASS_INTERFACE_OUT
        };
        usb_control_transfer(
            device_address,
            request_type,
            request,
            (selector as u16) << 8,
            interface as u16,
            data,
        )
    })
}
