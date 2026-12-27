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
    use socket::{bind, close, create_socket};
    use core::mem;

    crate::kprintln!("[network] Testing socket API...");

    let socket = match create_socket(2, 1, 6) {
        Ok(id) => id,
        Err(_) => {
            crate::kprintln!("NETWORK_TEST_FAIL TCP_CREATE");
            return;
        }
    };
    crate::kprintln!("[network] TCP socket created: handle={}", socket);

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: u32,
        sin_zero: [u8; 8],
    }
    let addr = SockAddrIn {
        sin_family: 2,
        sin_port: 0x2328u16.to_be(),
        sin_addr: 0x0100007Fu32.to_be(),
        sin_zero: [0; 8],
    };
    let addr_bytes: &[u8] = unsafe {
        core::slice::from_raw_parts(
            &addr as *const SockAddrIn as *const u8,
            mem::size_of::<SockAddrIn>(),
        )
    };
    if bind(socket, addr_bytes, addr_bytes.len() as i32) != 0 {
        crate::kprintln!("NETWORK_TEST_FAIL TCP_BIND");
        let _ = close(socket);
        return;
    }
    crate::kprintln!("[network] TCP socket bound to port 9000");
    let _ = close(socket);
    crate::kprintln!("[network] TCP socket closed");

    let udp_socket = match create_socket(2, 2, 17) {
        Ok(id) => id,
        Err(_) => {
            crate::kprintln!("NETWORK_TEST_FAIL UDP_CREATE");
            return;
        }
    };
    crate::kprintln!("[network] UDP socket created: handle={}", udp_socket);
    let _ = close(udp_socket);
    crate::kprintln!("[network] UDP socket closed");

    // Minimal TCP loopback: listen/connect/send/recv (no retransmit/wire).
    let srv = match create_socket(2, 1, 6) { Ok(id) => id, Err(_) => { crate::kprintln!("TCP_LOOPBACK_FAIL create_srv"); return; } };
    let cli = match create_socket(2, 1, 6) { Ok(id) => id, Err(_) => { crate::kprintln!("TCP_LOOPBACK_FAIL create_cli"); let _ = close(srv); return; } };
    let addr = SockAddrIn { sin_family: 2, sin_port: 0x1F90u16.to_be(), sin_addr: 0x0100007Fu32.to_be(), sin_zero: [0; 8] };
    let addr_bytes: &[u8] = unsafe { core::slice::from_raw_parts(&addr as *const SockAddrIn as *const u8, mem::size_of::<SockAddrIn>()) };
    if bind(srv, addr_bytes, addr_bytes.len() as i32) != 0 { crate::kprintln!("TCP_LOOPBACK_FAIL bind"); let _ = close(srv); let _ = close(cli); return; }
    if socket::listen(srv, 1) != 0 { crate::kprintln!("TCP_LOOPBACK_FAIL listen"); let _ = close(srv); let _ = close(cli); return; }
    let cst = socket::connect(cli, addr_bytes, addr_bytes.len() as i32);
    if cst != 0 { crate::kprintln!("[network] TCP_LOOPBACK_FAIL connect status={}", cst); let _ = close(srv); let _ = close(cli); return; }
    let payload = b"TCPLOOP";
    match socket::send(cli, payload, payload.len() as i32) {
        Ok(n) if n == payload.len() as i32 => {}
        _ => { crate::kprintln!("TCP_LOOPBACK_FAIL send"); let _ = close(srv); let _ = close(cli); return; }
    }
    let mut buf = [0u8; 16];
    let buf_len = buf.len() as i32;
    match socket::recv(srv, &mut buf, buf_len) {
        Ok(n) if n == payload.len() as i32 && &buf[..n as usize] == payload => {}
        _ => { crate::kprintln!("TCP_LOOPBACK_FAIL recv"); let _ = close(srv); let _ = close(cli); return; }
    }
    let _ = close(cli);
    let _ = close(srv);
    crate::kprintln!("TCP_LOOPBACK_OK");
}