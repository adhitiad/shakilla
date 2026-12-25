// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Address Resolution Protocol (ARP) implementation.
//!
//! Maps IPv4 addresses to MAC addresses for local network communication.

#[allow(dead_code)]
const ARP_HW_ETHERNET: u16 = 1;
#[allow(dead_code)]
const ARP_PROTO_IPV4: u16 = 0x0800;
#[allow(dead_code)]
const ARP_OP_REQUEST: u16 = 1;
#[allow(dead_code)]
const ARP_OP_REPLY: u16 = 2;

/// ARP packet structure (28 bytes).
#[repr(C,packed)]
#[allow(dead_code)]
pub struct ArpPacket {
    pub hw_type: u16,      // Hardware type (Ethernet = 1)
    pub proto_type: u16,   // Protocol type (IPv4 = 0x0800)
    pub hw_len: u8,        // Hardware address length (6 for MAC)
    pub proto_len: u8,     // Protocol address length (4 for IPv4)
    pub operation: u16,    // Operation (1=request, 2=reply)
    pub sender_mac: [u8; 6],  // Sender MAC address
    pub sender_ip: [u8; 4],   // Sender IP address
    pub target_mac: [u8; 6],  // Target MAC address
    pub target_ip: [u8; 4],   // Target IP address
}

impl ArpPacket {
    #[allow(dead_code)]
    pub const SIZE: usize = 28;

    #[allow(dead_code)]
    pub fn new_request() -> Self {
        Self {
            hw_type: u16::from_be(ARP_HW_ETHERNET),
            proto_type: u16::from_be(ARP_PROTO_IPV4),
            hw_len: 6,
            proto_len: 4,
            operation: u16::from_be(ARP_OP_REQUEST),
            sender_mac: [0; 6],
            sender_ip: [0; 4],
            target_mac: [0; 6],
            target_ip: [0; 4],
        }
    }

    #[allow(dead_code)]
    pub fn set_reply(&mut self, sender_mac: [u8; 6], sender_ip: [u8; 4], target_mac: [u8; 6]) {
        self.operation = u16::from_be(ARP_OP_REPLY);
        self.sender_mac = sender_mac;
        self.sender_ip = sender_ip;
        self.target_mac = target_mac;
        core::mem::swap(&mut self.target_mac, &mut self.sender_mac);
    }
}

/// ARP cache entry.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct ArpEntry {
    pub ip: [u8; 4],
    pub mac: [u8; 6],
    pub valid: bool,
}

#[allow(dead_code)]
static ARP_CACHE: spin::Mutex<[Option<ArpEntry>; 128]> = spin::Mutex::new([None; 128]);

/// Initialize ARP layer.
pub fn init() {
    // Initialize ARP cache
}

/// Look up MAC address for IP.
#[allow(dead_code)]
pub fn resolve(ip: [u8; 4]) -> Option<[u8; 6]> {
    let cache = ARP_CACHE.lock();
    for entry in cache.iter() {
        if let Some(e) = entry {
            if e.ip == ip && e.valid {
                return Some(e.mac);
            }
        }
    }
    None
}

/// Add/update ARP cache entry.
#[allow(dead_code)]
pub fn update(ip: [u8; 4], mac: [u8; 6]) {
    let mut cache = ARP_CACHE.lock();
    for entry in cache.iter_mut() {
        if entry.is_none() {
            *entry = Some(ArpEntry {
                ip,
                mac,
                valid: true,
            });
            return;
        }
        if let Some(e) = entry.as_mut() {
            if e.ip == ip {
                e.mac = mac;
                e.valid = true;
                return;
            }
        }
    }
}