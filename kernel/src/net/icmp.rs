// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Internet Control Message Protocol (ICMP) implementation.
//!
//! Handles ping (Echo Request/Reply) and error messages.

/// ICMP message types.
pub mod types {
    #[allow(dead_code)]
    pub const ECHO_REPLY: u8 = 0;
    #[allow(dead_code)]
    pub const DESTINATION_UNREACHABLE: u8 = 3;
    #[allow(dead_code)]
    pub const SOURCE_QUENCH: u8 = 4;
    #[allow(dead_code)]
    pub const REDIRECT: u8 = 5;
    #[allow(dead_code)]
    pub const ECHO_REQUEST: u8 = 8;
    #[allow(dead_code)]
    pub const TIME_EXCEEDED: u8 = 11;
    #[allow(dead_code)]
    pub const PARAMETER_PROBLEM: u8 = 12;
    #[allow(dead_code)]
    pub const TIMESTAMP_REQUEST: u8 = 13;
    #[allow(dead_code)]
    pub const TIMESTAMP_REPLY: u8 = 14;
}

/// ICMP header structure (4 bytes).
#[repr(C,packed)]
#[allow(dead_code)]
pub struct IcmpHeader {
    pub type_code: u8,
    pub code: u8,
    pub checksum: u16,
    pub rest: u16,  // Echo ID + Sequence OR other
}

impl IcmpHeader {
    #[allow(dead_code)]
    pub const SIZE: usize = 4;

    #[allow(dead_code)]
    pub fn echo_request(id: u16, seq: u16) -> Self {
        Self {
            type_code: types::ECHO_REQUEST,
            code: 0,
            checksum: 0,
            rest: u16::from_be((id << 8) | (seq & 0xFF)),
        }
    }

    #[allow(dead_code)]
    pub fn echo_reply(id: u16, seq: u16) -> Self {
        Self {
            type_code: types::ECHO_REPLY,
            code: 0,
            checksum: 0,
            rest: u16::from_be((id << 8) | (seq & 0xFF)),
        }
    }

    #[allow(dead_code)]
    pub fn calculate_checksum(&self) -> u16 {
        let bytes = unsafe {
            core::slice::from_raw_parts(
                self as *const Self as *const u8,
                core::mem::size_of::<Self>(),
            )
        };

        let mut sum: u32 = 0;
        for i in (0..bytes.len()).step_by(2) {
            sum += u32::from(bytes[i]) << 8 | u32::from(bytes[i + 1]);
        }
        while sum > 0xFFFF {
            sum = (sum & 0xFFFF) + (sum >> 16);
        }
        (!sum) as u16
    }
}

/// Initialize ICMP layer.
pub fn init() {
    // Initialize ICMP handlers
}

/// Process ICMP packet and return an echo-reply payload when valid.
#[allow(dead_code)]
pub fn process_packet(packet: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    if packet.len() < 8 {
        return None;
    }
    if packet[0] != types::ECHO_REQUEST || packet[1] != 0 {
        return None;
    }
    // Verify checksum over full ICMP message.
    let mut sum: u32 = 0;
    let mut i = 0usize;
    while i + 1 < packet.len() {
        sum += u32::from(packet[i]) << 8 | u32::from(packet[i + 1]);
        i += 2;
    }
    if i < packet.len() {
        sum += u32::from(packet[i]) << 8;
    }
    if super::fold_checksum(sum) != 0 {
        return None;
    }
    let mut reply = alloc::vec![0u8; packet.len()];
    reply.copy_from_slice(packet);
    reply[0] = types::ECHO_REPLY;
    reply[1] = 0;
    reply[2] = 0;
    reply[3] = 0;
    // Checksum over reply (type changed, checksum zeroed).
    let mut csum: u32 = 0;
    let mut j = 0usize;
    while j + 1 < reply.len() {
        csum += u32::from(reply[j]) << 8 | u32::from(reply[j + 1]);
        j += 2;
    }
    if j < reply.len() {
        csum += u32::from(reply[j]) << 8;
    }
    let checksum = super::fold_checksum(csum);
    reply[2] = (checksum >> 8) as u8;
    reply[3] = (checksum & 0xFF) as u8;
    Some(reply)
}