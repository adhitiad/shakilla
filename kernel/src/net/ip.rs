// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! IPv4 layer implementation.
//!
//! Handles IPv4 header parsing, checksum validation, and packet routing.

use super::super::drivers::framework::driver::DriverError;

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
    #[allow(dead_code)]
    pub const MIN_HEADER_LEN: usize = 20;

    /// Create a new IPv4 header.
    #[allow(dead_code)]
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

    /// Calculate IPv4 header checksum (RFC 791) over all header words.
    #[allow(dead_code)]
    pub fn checksum(&self) -> u16 {
        let bytes = unsafe {
            core::slice::from_raw_parts(
                self as *const Self as *const u8,
                core::mem::size_of::<Self>(),
            )
        };

        let mut sum: u32 = 0;
        let mut i = 0;
        while i + 1 < bytes.len() {
            sum += u32::from(bytes[i]) << 8 | u32::from(bytes[i + 1]);
            i += 2;
        }
        if i < bytes.len() {
            sum += u32::from(bytes[i]) << 8;
        }
        super::fold_checksum(sum)
    }

    /// Validate header checksum.
    #[allow(dead_code)]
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
    #[allow(dead_code)]
    pub const ICMP: u8 = 1;
    #[allow(dead_code)]
    pub const TCP: u8 = 6;
    #[allow(dead_code)]
    pub const UDP: u8 = 17;
}

/// Maximum transmission unit (standard Ethernet).
#[allow(dead_code)]
pub const MTU: usize = 1500;

/// Local IP address.
#[allow(dead_code)]
pub static LOCAL_IP: spin::Mutex<[u8; 4]> = spin::Mutex::new([0u8; 4]);

/// Set the local IP address.
#[allow(dead_code)]
pub fn set_local_ip(addr: [u8; 4]) {
    *LOCAL_IP.lock() = addr;
}

/// Initialize IP layer (placeholder for future use).
pub fn init() {
    // IP layer initialization
    // Will integrate with virtio-net driver for packet I/O
}

/// Process incoming IP packet and return the header.
#[allow(dead_code)]
pub fn receive_packet(packet: &mut [u8]) -> Result<IpHeader, DriverError> {
    if packet.len() < IpHeader::MIN_HEADER_LEN {
        return Err(DriverError::Internal("ip-packet-too-short"));
    }

    let header: IpHeader = unsafe {
        core::ptr::read_unaligned(packet.as_ptr() as *const IpHeader)
    };

    if !header.validate_checksum() {
        return Err(DriverError::Internal("ip-bad-checksum"));
    }

    let ihl = (header.version_ihl & 0x0F) as usize * 4;
    if ihl < IpHeader::MIN_HEADER_LEN {
        return Err(DriverError::Internal("ip-invalid-ihl"));
    }

    let total_len = u16::from_be(header.total_length) as usize;
    if total_len < ihl || total_len > packet.len() {
        return Err(DriverError::Internal("ip-total-length-invalid"));
    }
    if ihl > packet.len() {
        return Err(DriverError::Internal("ip-header-overflow"));
    }

    Ok(header)
}

/// Construct an IP packet with the given payload and protocol.
/// Returns a Vec containing the full IP packet.
#[allow(dead_code)]
pub fn construct_packet(
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    protocol: u8,
    payload: &[u8],
) -> alloc::vec::Vec<u8> {
    let mut packet = alloc::vec![0u8; IpHeader::MIN_HEADER_LEN + payload.len()];
    
    let header = IpHeader {
        version_ihl: 0x45,
        dscp_ecn: 0,
        total_length: (IpHeader::MIN_HEADER_LEN + payload.len()) as u16,
        identification: 0,
        flags_fragment: 0,
        ttl: 64,
        protocol,
        checksum: 0,
        src_addr: src_ip,
        dst_addr: dst_ip,
    };
    
    // Copy header bytes
    let header_bytes = unsafe {
        core::slice::from_raw_parts(
            &header as *const _ as *const u8,
            IpHeader::MIN_HEADER_LEN,
        )
    };
    packet[..IpHeader::MIN_HEADER_LEN].copy_from_slice(header_bytes);
    
    // Copy payload
    packet[IpHeader::MIN_HEADER_LEN..].copy_from_slice(payload);
    
    // Fix checksum
    let checksum = header.checksum();
    packet[10..12].copy_from_slice(&checksum.to_be_bytes());
    
    packet
}