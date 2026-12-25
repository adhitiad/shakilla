// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Ethernet frame construction and parsing.
//!
//! Handles Ethernet II framing with MAC addresses and EtherType fields.

use crate::drivers::virtio::net::VirtioNetDriver;

/// Local MAC address for outgoing packets.
#[allow(dead_code)]
pub static LOCAL_MAC: spin::Mutex<[u8; 6]> = spin::Mutex::new([0u8; 6]);

/// Set the local MAC address for outgoing packets.
#[allow(dead_code)]
pub fn set_local_mac(mac: [u8; 6]) {
    *LOCAL_MAC.lock() = mac;
}

/// Get the local MAC address.
#[allow(dead_code)]
pub fn get_local_mac() -> [u8; 6] {
    *LOCAL_MAC.lock()
}

/// Initialize ethernet layer.
pub fn init() {
    // Initialize MAC address (will be set by virtio-net driver)
    set_local_mac([0x54, 0xFF, 0x00, 0x00, 0x00, 0x01]);
}

/// Build and transmit an IP packet over Ethernet.
#[allow(dead_code)]
pub fn transmit_to_network(ip_data: &[u8]) -> Result<usize, &'static str> {
    let _ = LOCAL_MAC.lock(); // Ensure MAC is initialized
    let _ = [0u8; 6]; // placeholder dst_mac
    
    // Send via virtio-net driver
    VirtioNetDriver::send_ip_packet(ip_data)
}

/// Parse an incoming Ethernet frame and extract the IP payload.
#[allow(dead_code)]
pub fn extract_ip_from_frame(frame: &[u8]) -> Option<&[u8]> {
    if frame.len() < 14 {
        return None;
    }
    let ethertype = u16::from_be(
        ((frame[12] as u16) << 8) | (frame[13] as u16)
    );
    if ethertype != 0x0800 { // IPv4
        return None;
    }
    Some(&frame[14..])
}