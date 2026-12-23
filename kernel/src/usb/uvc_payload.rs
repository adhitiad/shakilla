//! UVC payload header parsing and frame assembly.
//!
//! Every UVC video streaming packet starts with a UVC payload header followed
//! by payload bytes. This module parses that header and reassembles payloads
//! into complete frames using the FID (frame ID) and EOF (end of frame) bits.
//!
//! It performs no video decoding: MJPEG/YUY2 frames are handed out as raw
//! byte buffers.

#![allow(dead_code)] // Structs and constants for TASK-15 driver framework

use alloc::vec::Vec;

/// Minimum payload header size (bHeaderLength + bmHeaderInfo).
pub const UVC_PAYLOAD_HEADER_MIN_LEN: usize = 2;

/// Bits of `bmHeaderInfo`.
pub mod uvc_header_bit {
    /// Frame ID: toggles for every new frame.
    pub const FID: u8 = 1 << 0;
    /// End of frame: last packet of the current frame.
    pub const EOF: u8 = 1 << 1;
    /// Presentation time stamp follows the header.
    pub const PTS: u8 = 1 << 2;
    /// Source clock reference follows the header.
    pub const SCR: u8 = 1 << 3;
    /// Reserved.
    pub const RES: u8 = 1 << 4;
    /// Still image.
    pub const STI: u8 = 1 << 5;
    /// Error: payload of the current frame is corrupted.
    pub const ERR: u8 = 1 << 6;
    /// End of header.
    pub const EOH: u8 = 1 << 7;
}

/// Parsed UVC payload header.
#[derive(Debug, Clone, Copy)]
pub struct UvcPayloadHeader {
    /// Total header length in bytes, including optional fields.
    pub header_len: u8,
    /// Frame ID bit.
    pub fid: bool,
    /// End-of-frame bit.
    pub eof: bool,
    /// Error bit: current frame payload is corrupted.
    pub err: bool,
    /// Presentation time stamp, when present and complete.
    pub pts: Option<u32>,
}

/// Parse the UVC payload header at the start of an isochronous packet.
pub fn parse_payload_header(packet: &[u8]) -> Result<UvcPayloadHeader, &'static str> {
    if packet.len() < UVC_PAYLOAD_HEADER_MIN_LEN {
        return Err("UVC: payload header too short");
    }

    let header_len = packet[0];
    let info = packet[1];

    if (header_len as usize) < UVC_PAYLOAD_HEADER_MIN_LEN || header_len as usize > packet.len() {
        return Err("UVC: invalid payload header length");
    }

    let has_pts = info & uvc_header_bit::PTS != 0;
    let pts = if has_pts && header_len as usize >= 6 {
        Some(u32::from_le_bytes([
            packet[2], packet[3], packet[4], packet[5],
        ]))
    } else {
        None
    };

    Ok(UvcPayloadHeader {
        header_len,
        fid: info & uvc_header_bit::FID != 0,
        eof: info & uvc_header_bit::EOF != 0,
        err: info & uvc_header_bit::ERR != 0,
        pts,
    })
}

/// One assembled frame (still encoded, e.g. MJPEG).
#[derive(Debug, Clone)]
pub struct UvcFrame {
    /// Raw frame payload without UVC payload headers.
    pub data: Vec<u8>,
    /// Frame ID the payloads belonged to.
    pub fid: bool,
    /// Presentation time stamp from the first packet, when present.
    pub pts: Option<u32>,
}

/// Bounded frame assembler driven by UVC payload headers.
///
/// Packets with a flipped FID start a new frame; the previous partial frame
/// is counted as dropped. A frame is emitted when a packet with EOF arrives.
pub struct UvcFrameAssembler {
    buffer: Vec<u8>,
    current_fid: Option<bool>,
    current_pts: Option<u32>,
    max_frame_size: usize,
    overflow: bool,
    frames_completed: u32,
    dropped: u32,
}

impl UvcFrameAssembler {
    /// Create an assembler that never buffers more than `max_frame_size` bytes.
    pub fn new(max_frame_size: usize) -> Self {
        Self {
            buffer: Vec::new(),
            current_fid: None,
            current_pts: None,
            max_frame_size: max_frame_size.max(1),
            overflow: false,
            frames_completed: 0,
            dropped: 0,
        }
    }

    /// Feed one isochronous packet (payload header included).
    ///
    /// Returns `Some(frame)` when the packet completed a frame.
    pub fn push_packet(&mut self, packet: &[u8]) -> Result<Option<UvcFrame>, &'static str> {
        let header = parse_payload_header(packet)?;

        if header.err {
            if !self.buffer.is_empty() || self.current_fid.is_some() {
                self.dropped += 1;
            }
            self.reset();
            return Ok(None);
        }

        // FID flip marks a frame boundary; discard the incomplete previous frame.
        match self.current_fid {
            Some(fid) if fid != header.fid => {
                if !self.buffer.is_empty() {
                    self.dropped += 1;
                }
                self.buffer.clear();
                self.overflow = false;
                self.current_fid = Some(header.fid);
                self.current_pts = header.pts;
            }
            None => {
                self.current_fid = Some(header.fid);
                self.current_pts = header.pts;
            }
            _ => {}
        }

        let payload = &packet[header.header_len as usize..];
        if !self.overflow {
            if self.buffer.len() + payload.len() > self.max_frame_size {
                self.overflow = true;
            } else {
                self.buffer.extend_from_slice(payload);
            }
        }

        if !header.eof {
            return Ok(None);
        }

        let frame = if self.overflow {
            self.dropped += 1;
            None
        } else {
            self.frames_completed += 1;
            Some(UvcFrame {
                data: core::mem::take(&mut self.buffer),
                fid: header.fid,
                pts: self.current_pts,
            })
        };
        self.reset();
        Ok(frame)
    }

    /// Return `(completed, dropped)` frame counters.
    pub fn stats(&self) -> (u32, u32) {
        (self.frames_completed, self.dropped)
    }

    fn reset(&mut self) {
        self.buffer.clear();
        self.current_fid = None;
        self.current_pts = None;
        self.overflow = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_two_packet_frame() {
        let mut asm = UvcFrameAssembler::new(64);
        // FID=0, no EOF, payload "AB".
        let first = [2u8, uvc_header_bit::EOH, b'A', b'B'];
        // FID=0, EOF, payload "CD".
        let second = [2u8, uvc_header_bit::EOH | uvc_header_bit::EOF, b'C', b'D'];

        assert!(matches!(asm.push_packet(&first), Ok(None)));
        match asm.push_packet(&second) {
            Ok(Some(frame)) => assert_eq!(frame.data.as_slice(), b"ABCD"),
            _ => panic!("frame was not assembled"),
        }
        assert_eq!(asm.stats(), (1, 0));
    }

    #[test]
    fn fid_flip_drops_partial_frame() {
        let mut asm = UvcFrameAssembler::new(64);
        let partial = [2u8, uvc_header_bit::EOH, b'A'];
        let next_frame = [2u8, uvc_header_bit::EOH | uvc_header_bit::FID | uvc_header_bit::EOF, b'B'];

        assert!(matches!(asm.push_packet(&partial), Ok(None)));
        match asm.push_packet(&next_frame) {
            Ok(Some(frame)) => assert_eq!(frame.data.as_slice(), b"B"),
            _ => panic!("frame was not assembled"),
        }
        assert_eq!(asm.stats(), (1, 1));
    }

    #[test]
    fn oversized_frame_is_dropped() {
        let mut asm = UvcFrameAssembler::new(3);
        let first = [2u8, uvc_header_bit::EOH, b'A', b'B'];
        let second = [2u8, uvc_header_bit::EOH | uvc_header_bit::EOF, b'C', b'D'];

        assert!(matches!(asm.push_packet(&first), Ok(None)));
        assert!(matches!(asm.push_packet(&second), Ok(None)));
        assert_eq!(asm.stats(), (0, 1));
    }

    #[test]
    fn error_bit_resets_frame() {
        let mut asm = UvcFrameAssembler::new(64);
        let partial = [2u8, uvc_header_bit::EOH, b'A'];
        let error = [2u8, uvc_header_bit::EOH | uvc_header_bit::ERR | uvc_header_bit::EOF, b'X'];

        assert!(matches!(asm.push_packet(&partial), Ok(None)));
        assert!(matches!(asm.push_packet(&error), Ok(None)));
        assert_eq!(asm.stats(), (0, 1));
    }
}
