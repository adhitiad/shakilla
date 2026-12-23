//! USB Video Class (UVC) descriptor structures.
//!
//! Packed C-struct representations of all UVC class-specific descriptors
//! defined in the USB Video Class Specification 1.5.

#![allow(dead_code)] // Structs for TASK-15 driver framework

use alloc::vec::Vec;

use crate::usb::uvc_defs::*;

// ---------------------------------------------------------------------------
// Common header
// ---------------------------------------------------------------------------

/// Common header for all class-specific descriptors.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcDescriptorHeader {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
}

// ---------------------------------------------------------------------------
// VideoControl descriptors
// ---------------------------------------------------------------------------

/// VideoControl Interface Header Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVCHeaderDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub bcd_uvc: u16,
    pub w_total_length: u16,
    pub dw_clock_frequency: u32,
    pub b_in_collection: u8,
    // Interface numbers follow (b_in_collection entries).
}

/// VideoControl Input Terminal Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVCInputTerminalDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_terminal_id: u8,
    pub w_terminal_type: u16,
    pub b_assoc_terminal: u8,
    pub i_terminal: u8,
}

/// VideoControl Output Terminal Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVCOutputTerminalDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_terminal_id: u8,
    pub w_terminal_type: u16,
    pub b_assoc_terminal: u8,
    pub b_source_id: u8,
    pub i_terminal: u8,
}

// ---------------------------------------------------------------------------
// VideoStreaming descriptors
// ---------------------------------------------------------------------------

/// VideoStreaming Input Header Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVSInputHeaderDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_num_formats: u8,
    pub w_total_length: u16,
    pub b_endpoint_address: u8,
    pub bm_info: u8,
    pub b_endpoint_link: u8,
    pub b_lock_delay_units: u8,
    pub w_lock_delay: u16,
}

/// VideoStreaming Format Uncompressed Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVSFormatUncompressedDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_format_index: u8,
    pub b_num_frame_descriptors: u8,
    pub guid_format: [u8; 16],
    pub b_bits_per_pixel: u8,
    pub b_default_frame_index: u8,
    pub b_aspect_ratio_x: u8,
    pub b_aspect_ratio_y: u8,
    pub bm_interlace_flags: u8,
    pub b_copy_protect: u8,
}

/// VideoStreaming Frame Uncompressed Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVSFrameUncompressedDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_frame_index: u8,
    pub b_num_capabilities: u8,
    pub w_width: u16,
    pub w_height: u16,
    pub dw_min_bit_rate: u32,
    pub dw_max_bit_rate: u32,
    pub dw_max_video_frame_buffer_size: u32,
    pub dw_default_frame_interval: u32,
    pub b_frame_interval_type: u8,
    // Frame intervals follow (dw_min_frame_interval entries).
}

/// VideoStreaming Format MJPEG Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVSFormatMJPEGDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_format_index: u8,
    pub b_num_frame_descriptors: u8,
    pub bm_flags: u8,
    pub b_default_frame_index: u8,
    pub b_aspect_ratio_x: u8,
    pub b_aspect_ratio_y: u8,
    pub bm_interlace_flags: u8,
    pub b_copy_protect: u8,
}

/// VideoStreaming Frame MJPEG Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVSFrameMJPEGDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_frame_index: u8,
    pub b_num_capabilities: u8,
    pub w_width: u16,
    pub w_height: u16,
    pub dw_min_bit_rate: u32,
    pub dw_max_bit_rate: u32,
    pub dw_max_video_frame_buffer_size: u32,
    pub dw_default_frame_interval: u32,
    pub b_frame_interval_type: u8,
}

/// VideoStreaming Color Matching Descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UvcVSColorMatchingDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_descriptor_subtype: u8,
    pub b_color_primaries: u8,
    pub b_transfer_characteristics: u8,
    pub b_coefficients: u8,
}

// ---------------------------------------------------------------------------
// Parsed UVC Device Information
// ---------------------------------------------------------------------------

/// Information about a UVC VideoControl interface.
#[derive(Debug, Clone)]
pub struct UvcVideoControlInfo {
    pub interface_number: u8,
    pub bcd_uvc: u16,
    pub total_length: u16,
    pub clock_frequency: u32,
    pub input_terminals: Vec<u8>, // terminal IDs
    pub output_terminals: Vec<u8>, // terminal IDs
}

/// Isochronous video streaming endpoint selected from the configuration descriptor.
#[derive(Debug, Clone, Copy)]
pub struct UvcIsoEndpointInfo {
    /// Full endpoint address including direction bit (usually 0x8x for IN).
    pub endpoint_address: u8,
    /// Endpoint number without direction bit.
    pub endpoint_number: u8,
    /// Maximum packet size advertised by the device.
    pub max_packet_size: u16,
    /// Polling interval in frames (bInterval from endpoint descriptor).
    pub interval: u8,
}

/// Information about a UVC VideoStreaming interface.
#[derive(Debug, Clone)]
pub struct UvcVideoStreamingInfo {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub endpoint_address: u8,
    pub iso_endpoint: Option<UvcIsoEndpointInfo>,
    pub formats: Vec<UvcVideoFormat>,
}

/// One parsed video format.
#[derive(Debug, Clone)]
pub struct UvcVideoFormat {
    pub format_index: u8,
    pub guid: [u8; 16],
    pub bits_per_pixel: u8,
    pub frames: Vec<UvcVideoFrame>,
}

/// One parsed video frame.
#[derive(Debug, Clone)]
pub struct UvcVideoFrame {
    pub frame_index: u8,
    pub width: u16,
    pub height: u16,
    pub default_frame_interval: u32,
}

/// Result of parsing a UVC device's descriptors.
#[derive(Debug, Clone)]
pub struct UvcDeviceInfo {
    pub video_control: Option<UvcVideoControlInfo>,
    pub video_streaming: Option<UvcVideoStreamingInfo>,
}
