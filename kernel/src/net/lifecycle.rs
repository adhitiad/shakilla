// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Networking stack lifecycle management.
//!
//! This module provides initialization that runs automatically when
//! the networking module is imported.

use super::arp;
use super::ethernet;
use super::icmp;
use super::ip;
use super::socket;
use super::tcp;
use super::udp;

/// Initialize networking subsystems.
fn _init_networking() {
    arp::init();
    ethernet::init();
    icmp::init();
    ip::init();
    socket::init();
    tcp::init();
    udp::init();
}

/// Ensure initialization happens on first use.
/// Uses a simple flag to prevent double initialization.
static NET_INITIALIZED: spin::Mutex<bool> = spin::Mutex::new(false);

/// Check if networking is initialized, initialize if not.
pub fn ensure_initialized() {
    let mut initialized = NET_INITIALIZED.lock();
    if !*initialized {
        _init_networking();
        *initialized = true;
    }
}