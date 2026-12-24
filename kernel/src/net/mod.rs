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
pub mod icmp;
pub mod ip;
pub mod socket;
#[cfg(feature = "tcp")]
pub mod tcp_placeholder;
pub mod tcp;
pub mod udp;

/// Networking stack initialization.
pub fn init() {
    arp::init();
    icmp::init();
    ip::init();
    udp::init();
    socket::init();
}