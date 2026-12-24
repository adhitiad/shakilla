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