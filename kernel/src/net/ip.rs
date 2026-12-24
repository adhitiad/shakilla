// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! IPv4 layer implementation.
//!
//! Handles IPv4 header parsing, checksum validation, and packet routing.

use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;

/// IPv4 header structure (20 bytes minimum).
#[repr(C,packed)]
pub struct IpHeader {
    pub version_ihl: u8,    // Version (4 bits) + IHL (4 bits)
    pub dscp_ecn: u8,       // DSCP + ECN
    pub total_length: u16,  // Total packet length
    pub identification: u16,
    pub flags_fragment: u16, // Flags (3 bits) + Fragment offset (13 bits)
    pub ttl: u8,            // Time to live
    pub protocol: u8,       // Next header protocol
    pub checksum: u16,      // Header checksum
    pub src_addr: [u8; 4],  // Source IP address
    pub dst_addr: [u8; 4],  // Destination IP address
}

impl IpHeader {
    /// Minimum header length in bytes (without options).
    pub const MIN_HEADER_LEN: usize = 20;

    /// Create a new IPv4 header.
    pub fn new() -> Self {
        Self {
            version_ihl: 0x45, // IPv4, 5-word header
            dscp_ecn: 0,
            total_length: 0,
            identification: 0,
            flags_fragment: 0,
            ttl: 64,
            protocol: 0,
            checksum: 0,
            src_addr: [0; 4],
            dst_addr: [0; 4],
        }
    }

    /// Calculate IPv4 header checksum (RFC 791).
    pub fn checksum(&self) -> u16 {
        let bytes = unsafe {
            core::slice::from_raw_parts(
                self as *const Self as *const u8,
                core::mem::size_of::<Self>(),
            )
        };

        let mut sum: u32 = 0;
        let mut i = 0;
        while i < bytes.len() {
            if i == 10 {
                // Skip checksum field
                i += 2;
                continue;
            }
            if i + 1 < bytes.len() {
                sum += u32::from_be_bytes([bytes[i], bytes[i + 1]]);
            }
            i += 2;
        }
        while sum > 0xFFFF {
            sum = (sum & 0xFFFF) + (sum >> 16);
        }
        !sum
    }

    /// Validate header checksum.
    pub fn validate_checksum(&self) -> bool {
        self.checksum() == 0
    }
}

impl Default for IpHeader {
    fn default() -> Self {
        Self::new()
    }
}

/// IP protocol numbers (assigned by IANA).
pub mod protocol {
    pub const ICMP: u8 = 1;
    pub const TCP: u8 = 6;
    pub const UDP: u8 = 17;
}

/// Maximum transmission unit (standard Ethernet).
pub const MTU: usize = 1500;

/// Initialize IP layer (placeholder for future use).
pub fn init() {
    // IP layer initialization
    // Will integrate with virtio-net driver for packet I/O
}

/// Process incoming IP packet.
pub fn receive_packet(packet: &mut [u8]) -> Result<IpHeader, DriverError> {
    if packet.len() < IpHeader::MIN_HEADER_LEN {
        return Err(DriverError::Internal("ip-packet-too-short"));
    }

    let header: IpHeader = unsafe {
        core::ptr::read(packet.as_ptr() as *const IpHeader)
    };

    if !header.validate_checksum() {
        return Err(DriverError::Internal("ip-bad-checksum"));
    }

    let ihl = (header.version_ihl & 0x0F) as usize * 4;
    if ihl < IpHeader::MIN_HEADER_LEN {
        return Err(DriverError::Internal("ip-invalid-ihl"));
    }

    if ihl > packet.len() {
        return Err(DriverError::Internal("ip-header-overflow"));
    }

    Ok(header)
}