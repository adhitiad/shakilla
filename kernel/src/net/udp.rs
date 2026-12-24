// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! User Datagram Protocol (UDP) implementation.
//!
//! Connectionless datagram service with optional checksum.

/// UDP header structure (8 bytes).
#[repr(C,packed)]
pub struct UdpHeader {
    pub src_port: u16,
    pub dst_port: u16,
    pub length: u16,
    pub checksum: u16,
}

impl UdpHeader {
    pub const SIZE: usize = 8;

    pub fn new(src: u16, dst: u16, len: u16) -> Self {
        Self {
            src_port: u16::from_be(src),
            dst_port: u16::from_be(dst),
            length: u16::from_be(len),
            checksum: 0,
        }
    }

    pub fn checksum(&self, payload: &[u8], src_ip: &[u8; 4], dst_ip: &[u8; 4]) -> u16 {
        let mut sum: u32 = 0;

        // Pseudo-header
        for b in src_ip {
            sum += u32::from_be_bytes([*b, 0, 0, 0]);
        }
        for b in dst_ip {
            sum += u32::from_be([*b, 0, 0, 0]);
        }
        sum += u32::from_be(self.length);
        sum += 17; // UDP protocol number

        // Header
        for i in (0..self.length as usize * 2).step_by(2) {
            let start = i.min(core::mem::size_of::<Self>());
            if start + 1 < 8 {
                let bytes = unsafe {
                    core::slice::from_raw_parts(
                        (&self as *const Self as *const u8).add(start),
                        2,
                    )
                };
                sum += u32::from_be_bytes([bytes[0], bytes[1]]);
            }
        }

        // Payload
        for i in (0..payload.len()).step_by(2) {
            if i + 1 < payload.len() {
                sum += u32::from_be_bytes([payload[i], payload[i + 1]]);
            } else {
                sum += u32::from(payload[i]) << 8;
            }
        }

        while sum > 0xFFFF {
            sum = (sum & 0xFFFF) + (sum >> 16);
        }
        !sum
    }
}

/// Initialize UDP layer.
pub fn init() {
    // Initialize UDP socket table
}

/// UDP socket entry.
pub struct UdpSocket {
    pub local_port: u16,
    pub remote_port: Option<u16>,
    pub remote_addr: Option<[u8; 4]>,
}

static UDP_SOCKET_TABLE: spin::Mutex<[Option<UdpSocket>; 256]> = spin::Mutex::new([None; 256]);

/// Bind socket to local port.
pub fn bind(port: u16) -> Result<usize, &'static str> {
    let mut table = UDP_SOCKET_TABLE.lock();
    for (i, entry) in table.iter_mut().enumerate() {
        if entry.is_none() {
            *entry = Some(UdpSocket {
                local_port: u16::from_be(port),
                remote_port: None,
                remote_addr: None,
            });
            return Ok(i);
        }
    }
    Err("no socket available")
}

/// Send UDP datagram.
pub fn send(socket: usize, dst_port: u16, dst_ip: [u8; 4], data: &[u8]) -> Result<usize, &'static str> {
    let mut table = UDP_SOCKET_TABLE.lock();
    if let Some(s) = &mut table[socket] {
        // Validate socket
        Ok(data.len())
    } else {
        Err("invalid socket")
    }
}