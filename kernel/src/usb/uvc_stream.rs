//! UVC streaming setup on top of UHCI isochronous transfers.
//!
//! Negotiates the VideoStreaming format and frame through VS_PROBE_CONTROL
//! and VS_COMMIT_CONTROL, selects the isochronous endpoint from the
//! configuration descriptor, enters the streaming alternate setting, schedules
//! an isochronous IN stream, reassembles payloads into frames and queues them
//! in a bounded frame buffer.
//!
//! YUY2 and MJPEG frames are decoded to RGB24 through `uvc_decoder`; frames
//! whose format has no decoder are queued still encoded.

use crate::usb::uhci_iso::{UhciIsoInStream, uhci_iso_schedule_in};
use crate::usb::uvc_decoder::{decode_frame, DecodedFrame, UvcPixelFormat};
use crate::usb::uvc_defs::UVC_CLASS_VIDEO;
use crate::usb::uvc_frame_buffer::UvcFrameBuffer;
use crate::usb::uvc_negotiate::{
    first_stream_request, negotiate_stream_control, probe_control_size, resolve_negotiated,
    NegotiatedStream,
};
use crate::usb::uvc_parse::parse_uvc_configuration;
use crate::usb::uvc_payload::UvcFrameAssembler;
use crate::usb::usb_device::{usb_set_configuration, usb_set_interface};

/// Maximum packet size accepted by UHCI isochronous transfer descriptors.
const UHCI_ISO_MAX_PACKET_SIZE: u16 = 1023;

/// Upper bound for one assembled frame (1 MiB).
const UVC_MAX_FRAME_SIZE: usize = 1024 * 1024;

/// Number of completed frames kept for consumers.
const UVC_FRAME_BUFFER_SLOTS: usize = 4;

/// Active UVC isochronous stream, if one has been scheduled.
static mut UVC_STREAM: Option<UhciIsoInStream> = None;
/// Frame assembler fed by the active stream.
static mut UVC_ASSEMBLER: Option<UvcFrameAssembler> = None;
/// Queue of completed frames.
static mut UVC_FRAME_BUFFER: Option<UvcFrameBuffer> = None;
/// Negotiated format of the frames produced by the stream.
static mut UVC_FORMAT: Option<NegotiatedStream> = None;
/// Number of complete frames assembled so far.
static mut UVC_FRAMES: u32 = 0;

/// Start UVC video streaming for an enumerated device.
///
/// `config_buf` is the full configuration descriptor for the selected
/// configuration. The function is safe to call for non-UVC devices; it returns
/// an error instead of changing state.
pub fn uvc_start_stream(
    device_address: u8,
    config_buf: &[u8],
) -> Result<(), &'static str> {
    if config_buf.len() < 9 {
        return Err("UVC: configuration descriptor too short");
    }

    let config_value = config_buf[5];
    if config_value == 0 {
        return Err("UVC: no configuration selected");
    }

    let uvc_info = parse_uvc_configuration(config_buf)?;
    let control_len = match uvc_info.video_control.as_ref() {
        Some(video_control) => probe_control_size(video_control.bcd_uvc),
        None => return Err("UVC: no VideoControl interface"),
    };
    let video_streaming = match uvc_info.video_streaming {
        Some(vs) => vs,
        None => return Err("UVC: no VideoStreaming interface"),
    };

    let iso_endpoint = match video_streaming.iso_endpoint {
        Some(ep) => ep,
        None => return Err("UVC: no isochronous IN endpoint"),
    };

    // Choose the first advertised format/frame as the starting proposal. The
    // device may answer with a different supported format, frame or interval
    // during probe, and that answer is what gets committed.
    let desired = first_stream_request(&video_streaming)?;

    crate::kprintln!(
        "[UVC] Video interface {} alt {}, ISO endpoint {:#04x}, max packet {}, interval {}",
        video_streaming.interface_number,
        video_streaming.alternate_setting,
        iso_endpoint.endpoint_address,
        iso_endpoint.max_packet_size,
        iso_endpoint.interval
    );

    usb_set_configuration(device_address, config_value)?;

    // VS_PROBE_CONTROL and VS_COMMIT_CONTROL are class interface requests
    // made while the VideoStreaming interface is in its zero-bandwidth
    // alternate setting. Enter the streaming setting only after commit.
    usb_set_interface(device_address, video_streaming.interface_number, 0)?;
    let negotiated_control = negotiate_stream_control(
        device_address,
        video_streaming.interface_number,
        control_len,
        desired,
    )?;
    let negotiated = resolve_negotiated(&video_streaming, &negotiated_control)?;

    crate::kprintln!(
        "[UVC] Negotiated format: {:?}, {}x{}, interval {}, frame max {}, payload max {}",
        negotiated.format,
        negotiated.width,
        negotiated.height,
        negotiated.frame_interval,
        negotiated.max_video_frame_size,
        negotiated.max_payload_transfer_size
    );

    usb_set_interface(
        device_address,
        video_streaming.interface_number,
        video_streaming.alternate_setting,
    )?;

    // UVC full-speed isochronous endpoints commonly use bInterval=1. Keep a
    // small bounded interval to avoid starving other schedules.
    let interval = if iso_endpoint.interval == 0 {
        1
    } else {
        iso_endpoint.interval.min(4) as u16
    };

    // The device's committed max payload cannot exceed the endpoint's
    // advertised packet size or UHCI's 11-bit iTD packet field.
    let packet_size = negotiated
        .max_payload_transfer_size
        .min(iso_endpoint.max_packet_size as u32)
        .min(UHCI_ISO_MAX_PACKET_SIZE as u32) as u16;
    if packet_size == 0 {
        return Err("UVC: zero isochronous packet size");
    }

    // One data page can hold at most 4096 / packet_size packets; the iTD page
    // can hold at most 128 descriptors.
    let max_by_buffer = (4096usize / packet_size as usize).max(1);
    let slot_count = max_by_buffer.min(128);

    let stream = uhci_iso_schedule_in(
        device_address,
        iso_endpoint.endpoint_number,
        packet_size,
        interval,
        slot_count,
    )?;

    let frame_limit = negotiated
        .max_video_frame_size
        .min(UVC_MAX_FRAME_SIZE as u32) as usize;

    unsafe {
        UVC_ASSEMBLER = Some(UvcFrameAssembler::new(frame_limit));
        UVC_FRAME_BUFFER = Some(UvcFrameBuffer::new(UVC_FRAME_BUFFER_SLOTS));
        UVC_FORMAT = Some(negotiated);
        UVC_STREAM = Some(stream);
    }

    crate::kprintln!(
        "[UVC] Isochronous IN stream scheduled: dev={}, slots={}, packet={} bytes",
        device_address,
        slot_count,
        packet_size
    );

    Ok(())
}

/// Poll the active UVC stream, assemble payloads into frames and queue them.
pub fn uvc_poll() {
    unsafe {
        let stream = match UVC_STREAM.as_ref() {
            Some(stream) => stream,
            None => return,
        };
        let assembler = match UVC_ASSEMBLER.as_mut() {
            Some(assembler) => assembler,
            None => return,
        };
        let buffer = match UVC_FRAME_BUFFER.as_mut() {
            Some(buffer) => buffer,
            None => return,
        };

        stream.poll_packets(|packet| match assembler.push_packet(packet) {
            Ok(Some(frame)) => {
                let bytes = frame.data.len();
                buffer.push(frame);
                UVC_FRAMES += 1;
                // Log only the first frame: at video rates the serial log
                // would otherwise dominate the run.
                if UVC_FRAMES == 1 {
                    crate::kprintln!("[UVC] First frame assembled: {} bytes", bytes);
                }
            }
            Ok(None) => {}
            Err(e) => crate::kprintln!("[UVC] Payload error: {}", e),
        });
    }
}

/// Pop the oldest assembled frame without decoding it.
pub fn uvc_take_frame() -> Option<crate::usb::uvc_payload::UvcFrame> {
    unsafe {
        match UVC_FRAME_BUFFER.as_mut() {
            Some(buffer) => buffer.pop(),
            None => None,
        }
    }
}

/// Pop the oldest assembled frame and decode it with the negotiated format.
///
/// YUY2 and MJPEG become RGB24; decoder-less formats stay encoded.
pub fn uvc_take_decoded_frame() -> Option<DecodedFrame> {
    let frame = uvc_take_frame()?;
    let stream_format = unsafe { UVC_FORMAT };
    let (format, width, height) = match stream_format {
        Some(f) => (f.format, f.width, f.height),
        None => (UvcPixelFormat::Unknown, 0, 0),
    };

    match decode_frame(format, frame.data, width, height) {
        Ok(decoded) => Some(decoded),
        Err(e) => {
            crate::kprintln!("[UVC] Decode error: {}", e);
            None
        }
    }
}

/// Number of complete frames assembled since the stream started.
pub fn uvc_frame_count() -> u32 {
    unsafe { UVC_FRAMES }
}

/// Return whether a UVC stream is currently scheduled.
pub fn uvc_stream_active() -> bool {
    unsafe { UVC_STREAM.is_some() }
}

/// Probe whether a configuration descriptor contains UVC video interfaces.
pub fn config_contains_uvc(config_buf: &[u8]) -> bool {
    if config_buf.len() < 9 {
        return false;
    }

    let mut offset = 9usize;
    while offset + 9 <= config_buf.len() {
        let b_length = config_buf[offset] as usize;
        if b_length == 0 {
            break;
        }
        if config_buf[offset + 1] == 0x04
            && config_buf[offset + 5] == UVC_CLASS_VIDEO
        {
            return true;
        }
        offset += b_length;
    }

    false
}
