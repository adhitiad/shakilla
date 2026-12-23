//! USB Video Class (UVC) constant definitions.
//!
//! Class codes, subclass codes, descriptor subtypes, class-specific requests,
//! control selectors, and payload format GUIDs.
//!
//! Reference: USB Video Class Specification 1.5.

#![allow(dead_code)] // Constants for TASK-15 driver framework

// ---------------------------------------------------------------------------
// UVC Class / Subclass / Protocol
// ---------------------------------------------------------------------------

/// USB Video Class code (0x0E).
pub const UVC_CLASS_VIDEO: u8 = 0x0E;

/// UVC subclass codes.
pub mod uvc_subclass {
    pub const UNDEFINED: u8 = 0x00;
    pub const VIDEO_CONTROL: u8 = 0x01;
    pub const VIDEO_STREAMING: u8 = 0x02;
    pub const VIDEO_INTERFACE_COLLECTION: u8 = 0x03;
}

/// UVC protocol code (undefined).
pub const UVC_PROTOCOL_UNDEFINED: u8 = 0x00;

// ---------------------------------------------------------------------------
// UVC Interface Descriptor Subtypes (VideoControl & VideoStreaming)
// ---------------------------------------------------------------------------

pub mod uvc_descriptor_subtype {
    pub const UNDEFINED: u8 = 0x00;
    pub const VC_HEADER: u8 = 0x01;
    pub const VC_INPUT_TERMINAL: u8 = 0x02;
    pub const VC_OUTPUT_TERMINAL: u8 = 0x03;
    pub const VC_SELECTOR_UNIT: u8 = 0x04;
    pub const VC_PROCESSING_UNIT: u8 = 0x05;
    pub const VC_EXTENSION_UNIT: u8 = 0x06;

    pub const VS_INPUT_HEADER: u8 = 0x01;
    pub const VS_OUTPUT_HEADER: u8 = 0x02;
    pub const VS_STILL_IMAGE_FRAME: u8 = 0x03;
    pub const VS_FORMAT_UNCOMPRESSED: u8 = 0x04;
    pub const VS_FRAME_UNCOMPRESSED: u8 = 0x05;
    pub const VS_FORMAT_MJPEG: u8 = 0x06;
    pub const VS_FRAME_MJPEG: u8 = 0x07;
    pub const VS_COLOR_MATCHING: u8 = 0x0D;
}

// ---------------------------------------------------------------------------
// UVC Class-Specific Requests
// ---------------------------------------------------------------------------

pub mod uvc_request {
    pub const GET_CUR: u8 = 0x81;
    pub const GET_MIN: u8 = 0x82;
    pub const GET_MAX: u8 = 0x83;
    pub const GET_RES: u8 = 0x84;
    pub const GET_LEN: u8 = 0x85;
    pub const GET_INFO: u8 = 0x86;
    pub const GET_DEF: u8 = 0x87;
    pub const SET_CUR: u8 = 0x01;
    pub const SET_MIN: u8 = 0x02;
    pub const SET_MAX: u8 = 0x03;
    pub const SET_RES: u8 = 0x04;
    pub const SET_LEN: u8 = 0x05;
    pub const SET_INFO: u8 = 0x06;
    pub const SET_DEF: u8 = 0x07;
}

// ---------------------------------------------------------------------------
// UVC Control Selectors (VideoControl)
// ---------------------------------------------------------------------------

pub mod uvc_control_selector {
    pub const VC_CONTROL_UNDEFINED: u8 = 0x00;
    pub const VC_VIDEO_POWER_MODE: u8 = 0x01;
    pub const VC_REQUEST_ERROR_CODE_CONTROL: u8 = 0x02;
}

// ---------------------------------------------------------------------------
// UVC Control Selectors (VideoStreaming)
// ---------------------------------------------------------------------------

pub mod uvc_vs_control_selector {
    pub const VS_CONTROL_UNDEFINED: u8 = 0x00;
    pub const VS_PROBE_CONTROL: u8 = 0x01;
    pub const VS_COMMIT_CONTROL: u8 = 0x02;
    pub const VS_STILL_PROBE_CONTROL: u8 = 0x03;
    pub const VS_STILL_COMMIT_CONTROL: u8 = 0x04;
    pub const VS_STILL_IMAGE_TRIGGER_CONTROL: u8 = 0x05;
    pub const VS_STREAM_ERROR_CODE_CONTROL: u8 = 0x06;
    pub const VS_GENERATE_KEY_FRAME_CONTROL: u8 = 0x07;
    pub const VS_UPDATE_FRAME_SEGMENT_CONTROL: u8 = 0x08;
    pub const VS_SYNCH_DELAY_CONTROL: u8 = 0x09;
}

// ---------------------------------------------------------------------------
// Video Payload Format GUIDs (first four bytes are the FourCC)
// ---------------------------------------------------------------------------

/// FourCC prefix of the YUY2 (YUV 4:2:2) uncompressed format GUID.
pub const UVC_GUID_YUY2: [u8; 4] = *b"YUY2";
/// FourCC prefix of the MJPEG compressed format GUID.
pub const UVC_GUID_MJPG: [u8; 4] = *b"MJPG";
