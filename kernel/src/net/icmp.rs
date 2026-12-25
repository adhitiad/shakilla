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

/// Process ICMP packet and return echo reply header if ECHO_REQUEST.
#[allow(dead_code)]
pub fn process_packet(packet: &[u8]) -> Option<(IcmpHeader, [u8; 32])> {
    if packet.len() < IcmpHeader::SIZE {
        return None;
    }

    let header: IcmpHeader = unsafe {
        core::ptr::read(packet.as_ptr() as *const IcmpHeader)
    };

    match header.type_code {
        types::ECHO_REQUEST => {
            // Prepare echo reply
            let mut reply_data = [0u8; 32];
            reply_data[0] = types::ECHO_REPLY;
            reply_data[1] = header.code;
            let checksum = header.calculate_checksum();
            reply_data[2] = (checksum >> 8) as u8;
            reply_data[3] = checksum as u8;
            Some((header, reply_data))
        }
        _ => None,
    }
}