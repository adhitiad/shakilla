// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! User Datagram Protocol (UDP) implementation.
//!
//! Connectionless datagram service with optional checksum.

use crate::drivers::virtio::net::VirtioNetDriver;
use super::ip;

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
            sum += u32::from(*b) << 24;
        }
        for b in dst_ip {
            sum += u32::from(*b) << 24;
        }
        sum += u32::from(self.length);
        sum += 17; // UDP protocol number

        // Header
        let bytes = unsafe {
            core::slice::from_raw_parts(
                self as *const Self as *const u8,
                core::mem::size_of::<Self>(),
            )
        };
        for i in (0..bytes.len()).step_by(2) {
            sum += u32::from(bytes[i]) << 8 | u32::from(bytes[i + 1]);
        }

        // Payload
        for i in (0..payload.len()).step_by(2) {
            if i + 1 < payload.len() {
                sum += u32::from(payload[i]) << 8 | u32::from(payload[i + 1]);
            } else {
                sum += u32::from(payload[i]) << 8;
            }
        }

        while sum > 0xFFFF {
            sum = (sum & 0xFFFF) + (sum >> 16);
        }
        (!sum) as u16
    }
}

/// Initialize UDP layer.
pub fn init() {
    // Initialize UDP socket table
}

/// UDP socket entry.
#[allow(dead_code)] // Scheduled for future network stack integration (Phase 4-5)
#[derive(Clone, Copy)]
pub struct UdpSocket {
    pub local_port: u16,
    pub remote_port: Option<u16>,
    pub remote_addr: Option<[u8; 4]>,
}

#[allow(dead_code)] // Scheduled for future network stack integration (Phase 4-5)
static UDP_SOCKET_TABLE: spin::Mutex<[Option<UdpSocket>; 256]> = spin::Mutex::new([const { None }; 256]);

/// Bind socket to local port.
#[allow(dead_code)] // Scheduled for future network stack integration (Phase 4-5)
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

/// Send UDP datagram through the network.
#[allow(dead_code)] // Scheduled for future network stack integration (Phase 4-5)
pub fn send(socket: usize, dst_port: u16, dst_ip: [u8; 4], data: &[u8]) -> Result<usize, &'static str> {
    let table = UDP_SOCKET_TABLE.lock();
    if let Some(s) = &table[socket] {
        // Build UDP header
        let udp_len = (UdpHeader::SIZE + data.len()) as u16;
        let header = UdpHeader::new(s.local_port, dst_port, udp_len);
        
        // Build complete UDP datagram
        let mut datagram = alloc::vec![0u8; UdpHeader::SIZE + data.len()];
        let header_bytes = unsafe {
            core::slice::from_raw_parts(
                &header as *const _ as *const u8,
                UdpHeader::SIZE,
            )
        };
        datagram[..UdpHeader::SIZE].copy_from_slice(header_bytes);
        datagram[UdpHeader::SIZE..].copy_from_slice(data);
        
        // Calculate and set checksum
        let checksum = header.checksum(&datagram[UdpHeader::SIZE..], &s.remote_addr.unwrap_or([0; 4]), &dst_ip);
        datagram[3] = (checksum >> 8) as u8;
        datagram[4] = checksum as u8;
        
        // Build IP packet
        let src_ip = ip::LOCAL_IP.lock();
        let ip_packet = ip::construct_packet(*src_ip, dst_ip, ip::protocol::UDP, &datagram);
        
        // Send via virtio-net
        let sent = VirtioNetDriver::send_ip_packet(&ip_packet)?;
        Ok(sent)
    } else {
        Err("invalid socket")
    }
}

/// Send raw UDP datagram (internal helper for socket layer).
pub fn send_raw(src_port: u16, dst_port: u16, dst_ip: [u8; 4], data: &[u8]) -> Result<usize, &'static str> {
    // Build UDP header
    let udp_len = (UdpHeader::SIZE + data.len()) as u16;
    let header = UdpHeader::new(src_port, dst_port, udp_len);
    
    // Build complete UDP datagram
    let mut datagram = alloc::vec![0u8; UdpHeader::SIZE + data.len()];
    let header_bytes = unsafe {
        core::slice::from_raw_parts(
            &header as *const _ as *const u8,
            UdpHeader::SIZE,
        )
    };
    datagram[..UdpHeader::SIZE].copy_from_slice(header_bytes);
    datagram[UdpHeader::SIZE..].copy_from_slice(data);
    
    // Calculate and set checksum
    let checksum = header.checksum(&datagram[UdpHeader::SIZE..], &[0; 4], &dst_ip);
    datagram[2] = (checksum >> 8) as u8;
    datagram[3] = checksum as u8;
    
    // Build IP packet
    let src_ip = ip::LOCAL_IP.lock();
    let ip_packet = ip::construct_packet(*src_ip, dst_ip, ip::protocol::UDP, &datagram);
    
    // Send via virtio-net
    VirtioNetDriver::send_ip_packet(&ip_packet)
}