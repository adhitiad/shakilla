// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Networking stack: IP, ARP, ICMP, UDP, TCP with socket API.
//!
//! This is a minimal TCP/IP implementation built on the virtio-net driver.
//! Full networking stack validation comes in Phase 1.

pub mod arp;
pub mod ethernet;
pub mod icmp;
pub mod ip;
pub mod lifecycle;
pub mod socket;
#[allow(non_snake_case)]
pub mod tcp;
pub mod udp;

// Re-export lifecycle for explicit initialization
pub use lifecycle::ensure_initialized;

/// Networking stack initialization entry point.
pub fn init() {
    ensure_initialized();
}

/// Fold a 32-bit one's-complement sum and return the checksum.
pub(crate) fn fold_checksum(mut sum: u32) -> u16 {
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    (!sum) as u16
}

/// Socket API self-test: verify socket creation and binding work.
/// Prints NETWORK_TEST_OK on success, NETWORK_TEST_FAIL on failure.
pub fn selftest() {
    use socket::{create_socket, bind, close};
    use core::mem;

    crate::kprintln!("[network] Testing socket API...");

    // Test TCP socket creation and binding
    let socket = create_socket(2, 1, 6); // AF_INET, SOCK_STREAM, IPPROTO_TCP
    if socket < 0 {
        crate::kprintln!("NETWORK_TEST_FAIL TCP_CREATE");
        return;
    }
    crate::kprintln!("[network] TCP socket created: handle={}", socket);

    // Bind to localhost:9000 (127.0.0.1:9000 in network byte order)
    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: u32,
        sin_zero: [u8; 8],
    }

    let addr = SockAddrIn {
        sin_family: 2, // AF_INET
        sin_port: 0x2328u16.to_be(), // 9000 in network byte order
        sin_addr: 0x0100007Fu32.to_be(), // 127.0.0.1 in network byte order
        sin_zero: [0; 8],
    };

    let addr_bytes: &[u8] = unsafe {
        core::slice::from_raw_parts(
            &addr as *const SockAddrIn as *const u8,
            mem::size_of::<SockAddrIn>(),
        )
    };

    let result = bind(socket, addr_bytes, addr_bytes.len() as i32);
    if result != 0 {
        crate::kprintln!("NETWORK_TEST_FAIL TCP_BIND");
        close(socket);
        return;
    }
    crate::kprintln!("[network] TCP socket bound to port 9000");

    // Close socket
    close(socket);
    crate::kprintln!("[network] TCP socket closed");

    // Test UDP socket creation
    let udp_socket = create_socket(2, 2, 17); // AF_INET, SOCK_DGRAM, IPPROTO_UDP
    if udp_socket < 0 {
        crate::kprintln!("NETWORK_TEST_FAIL UDP_CREATE");
        return;
    }
    crate::kprintln!("[network] UDP socket created: handle={}", udp_socket);

    close(udp_socket);
    crate::kprintln!("[network] UDP socket closed");

    crate::kprintln!("NETWORK_TEST_OK");
}