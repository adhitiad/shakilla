//! Boot-time self test for UVC VS_PROBE_CONTROL / VS_COMMIT_CONTROL
//! negotiation.
//!
//! QEMU has no UVC camera, so a mock control-transfer closure plays the
//! device role: it checks the host's probe request, returns a probe answer
//! with device-filled payload/frame limits, and verifies that the commit
//! payload is identical to the probe answer.

use crate::usb::uvc_decoder::UvcPixelFormat;
use crate::usb::uvc_defs::{uvc_request, uvc_vs_control_selector};
use crate::usb::uvc_negotiate::{
    decode_probe_control, encode_probe_control, first_stream_request, negotiate_control_with,
    probe_control_size, resolve_negotiated, UvcStreamControl,
};
use crate::usb::uvc_parse::parse_uvc_configuration;
use crate::usb::uvc_selftest::SYNTHETIC_UVC_CONFIG;

/// Synthetic device answer for the 640x480 YUY2 frame in the test config.
fn device_answer() -> UvcStreamControl {
    UvcStreamControl {
        b_format_index: 1,
        b_frame_index: 1,
        dw_frame_interval: 333_333,
        dw_max_video_frame_size: 614_400,
        dw_max_payload_transfer_size: 512,
        dw_clock_frequency: 48_000_000,
        ..UvcStreamControl::default()
    }
}

/// Run PROBE/COMMIT negotiation checks against the synthetic descriptors.
pub(crate) fn check_negotiation() -> Result<(), &'static str> {
    use crate::usb::uvc_negotiate::{
        PROBE_CONTROL_UVC10_LEN, PROBE_CONTROL_UVC11_LEN, PROBE_CONTROL_UVC15_LEN,
    };

    let info = parse_uvc_configuration(&SYNTHETIC_UVC_CONFIG)?;
    let streaming = info
        .video_streaming
        .ok_or("UVC negotiation self-test: no VideoStreaming interface")?;
    let desired = first_stream_request(&streaming)?;
    if desired.b_format_index != 1
        || desired.b_frame_index != 1
        || desired.dw_frame_interval != 333_333
        || desired.dw_max_video_frame_size != 0
        || desired.dw_max_payload_transfer_size != 0
    {
        return Err("UVC negotiation self-test: wrong probe request");
    }
    if probe_control_size(0x0100) != PROBE_CONTROL_UVC10_LEN
        || probe_control_size(0x0110) != PROBE_CONTROL_UVC11_LEN
        || probe_control_size(0x0150) != PROBE_CONTROL_UVC15_LEN
    {
        return Err("UVC negotiation self-test: wrong probe control size");
    }

    // Round-trip the UVC 1.0 (26-byte), 1.1 (34-byte) and 1.5 (48-byte) layouts.
    let full = UvcStreamControl {
        bm_hint: 1,
        b_format_index: 1,
        b_frame_index: 1,
        dw_frame_interval: 333_333,
        w_key_frame_rate: 5,
        w_delay: 10,
        dw_max_video_frame_size: 614_400,
        dw_max_payload_transfer_size: 512,
        dw_clock_frequency: 48_000_000,
        bm_framing_info: 1,
        b_preferred_version: 1,
        b_min_version: 1,
        b_max_version: 2,
        ..UvcStreamControl::default()
    };
    let mut bytes11 = [0u8; PROBE_CONTROL_UVC11_LEN];
    encode_probe_control(&full, &mut bytes11)?;
    if decode_probe_control(&bytes11)? != full {
        return Err("UVC negotiation self-test: UVC 1.1 round-trip mismatch");
    }
    let mut bytes15 = [0xCCu8; PROBE_CONTROL_UVC15_LEN];
    encode_probe_control(&full, &mut bytes15)?;
    if decode_probe_control(&bytes15)? != full {
        return Err("UVC negotiation self-test: UVC 1.5 round-trip mismatch");
    }
    for byte in &bytes15[PROBE_CONTROL_UVC11_LEN..] {
        if *byte != 0 {
            return Err("UVC negotiation self-test: UVC 1.5 extension not zeroed");
        }
    }
    let mut bytes10 = [0u8; PROBE_CONTROL_UVC10_LEN];
    encode_probe_control(&full, &mut bytes10)?;
    let short = decode_probe_control(&bytes10)?;
    if short.b_format_index != 1
        || short.dw_frame_interval != 333_333
        || short.w_key_frame_rate != 5
        || short.w_delay != 10
        || short.dw_max_payload_transfer_size != 512
        || short.dw_clock_frequency != 0
        || short.b_max_version != 0
    {
        return Err("UVC negotiation self-test: UVC 1.0 round-trip mismatch");
    }
    if decode_probe_control(&bytes10[..PROBE_CONTROL_UVC10_LEN - 1]).is_ok() {
        return Err("UVC negotiation self-test: short control accepted");
    }

    let control_len = probe_control_size(0x0110);
    let mut saw_set_probe = false;
    let mut saw_get_probe = false;
    let mut saw_commit = false;
    let mut last_response = [0u8; PROBE_CONTROL_UVC11_LEN];
    let response = negotiate_control_with(control_len, desired, |request, selector, data| {
        if data.len() != control_len {
            return Err("UVC negotiation self-test: wrong transfer length");
        }
        match (request, selector) {
            (uvc_request::SET_CUR, uvc_vs_control_selector::VS_PROBE_CONTROL) => {
                if saw_set_probe {
                    return Err("UVC negotiation self-test: duplicate probe set");
                }
                let probe = decode_probe_control(data)?;
                if probe.b_format_index != desired.b_format_index
                    || probe.b_frame_index != desired.b_frame_index
                    || probe.dw_frame_interval != desired.dw_frame_interval
                    || probe.dw_max_video_frame_size != 0
                    || probe.dw_max_payload_transfer_size != 0
                {
                    return Err("UVC negotiation self-test: malformed probe set");
                }
                saw_set_probe = true;
                Ok(())
            }
            (uvc_request::GET_CUR, uvc_vs_control_selector::VS_PROBE_CONTROL) => {
                if !saw_set_probe || saw_get_probe {
                    return Err("UVC negotiation self-test: probe get out of order");
                }
                encode_probe_control(&device_answer(), data)?;
                last_response[..control_len].copy_from_slice(data);
                saw_get_probe = true;
                Ok(())
            }
            (uvc_request::SET_CUR, uvc_vs_control_selector::VS_COMMIT_CONTROL) => {
                if !saw_get_probe || saw_commit {
                    return Err("UVC negotiation self-test: commit out of order");
                }
                if data[..] != last_response[..control_len] {
                    return Err("UVC negotiation self-test: commit differs from probe");
                }
                saw_commit = true;
                Ok(())
            }
            _ => Err("UVC negotiation self-test: unexpected control request"),
        }
    })?;
    if !saw_set_probe || !saw_get_probe || !saw_commit {
        return Err("UVC negotiation self-test: incomplete probe/commit sequence");
    }
    if response != device_answer() {
        return Err("UVC negotiation self-test: wrong probe response");
    }

    let negotiated = resolve_negotiated(&streaming, &response)?;
    if negotiated.width != 640
        || negotiated.height != 480
        || negotiated.format != UvcPixelFormat::Yuy2
        || negotiated.frame_interval != 333_333
        || negotiated.max_video_frame_size != 614_400
        || negotiated.max_payload_transfer_size != 512
    {
        return Err("UVC negotiation self-test: wrong negotiated stream");
    }

    let mut bad = response;
    bad.b_format_index = 9;
    if resolve_negotiated(&streaming, &bad).is_ok() {
        return Err("UVC negotiation self-test: unknown format accepted");
    }
    bad = response;
    bad.b_frame_index = 9;
    if resolve_negotiated(&streaming, &bad).is_ok() {
        return Err("UVC negotiation self-test: unknown frame accepted");
    }
    bad = response;
    bad.dw_frame_interval = 0;
    if resolve_negotiated(&streaming, &bad).is_ok() {
        return Err("UVC negotiation self-test: zero interval accepted");
    }
    bad = response;
    bad.dw_max_video_frame_size = 0;
    if resolve_negotiated(&streaming, &bad).is_ok() {
        return Err("UVC negotiation self-test: zero frame size accepted");
    }
    bad = response;
    bad.dw_max_payload_transfer_size = 0;
    if resolve_negotiated(&streaming, &bad).is_ok() {
        return Err("UVC negotiation self-test: zero payload size accepted");
    }

    // A device that rejects COMMIT must fail negotiation, not silently pass.
    let rejected = negotiate_control_with(control_len, desired, |request, selector, data| {
        if request == uvc_request::GET_CUR
            && selector == uvc_vs_control_selector::VS_PROBE_CONTROL
        {
            encode_probe_control(&device_answer(), data)?;
        }
        if selector == uvc_vs_control_selector::VS_COMMIT_CONTROL {
            return Err("UVC negotiation self-test: commit rejected by device");
        }
        Ok(())
    });
    if rejected.is_ok() {
        return Err("UVC negotiation self-test: rejected commit reported success");
    }

    Ok(())
}
