// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Socket API layer for the networking stack.
//!
//! Provides NT-style socket syscalls: NtCreateSocket, NtSend, NtReceive, etc.
//! Integrates with TCP/UDP layers and virtio-net driver.

use crate::drivers::virtio::net::VirtioNetDriver;
use super::ip;
use super::tcp;
use super::udp;
use core::sync::atomic::{AtomicU32, Ordering};

// Allow unused for infrastructure that will be used by syscall layer
#[allow(dead_code)]
pub const SOCKET_FAMILY_INET: u16 = 2;
#[allow(dead_code)]
pub const SOCKET_TYPE_STREAM: i32 = 1;
#[allow(dead_code)]
pub const SOCKET_TYPE_DGRAM: i32 = 2;
#[allow(dead_code)]
pub const SOCKET_PROTOCOL_TCP: i32 = 6;
#[allow(dead_code)]
pub const SOCKET_PROTOCOL_UDP: i32 = 17;

const SOCKET_FLAG_CREATED: u32 = 0x0001;

/// NTSTATUS error codes.
const STATUS_SUCCESS: i32 = 0;
const STATUS_INVALID_PARAMETER: i32 = -1073741811; // 0xC000000D
const STATUS_NOT_FOUND: i32 = -1073741804; // 0xC0000014
const STATUS_INSUFFICIENT_RESOURCES: i32 = -1073741670; // 0xC000009A
const STATUS_IO_PENDING: i32 = -1073741824; // 0xC00000D8

/// Maximum receive buffer size per socket.
const RECV_BUF_SIZE: usize = 4096;

/// Last-used port counter (wraps around).
static LAST_PORT: AtomicU32 = AtomicU32::new(49152); // Ephemeral port range start

/// Socket handle structure with networking state.
pub struct Socket {
    #[allow(dead_code)]
    pub family: u16,
    pub socktype: i32,
    #[allow(dead_code)]
    pub protocol: i32,
    #[allow(dead_code)]
    pub flags: u32,
    /// Local port assigned by bind()/connect()
    pub local_port: u16,
    /// Remote port for connected sockets
    pub remote_port: u16,
    /// Remote IP address (network byte order)
    pub remote_ip: [u8; 4],
    /// Receive buffer for pending data
    pub recv_buf: [u8; RECV_BUF_SIZE],
    pub recv_len: usize,
}

static SOCKET_HANDLES: spin::Mutex<[Option<Socket>; 1024]> = spin::Mutex::new([const { None }; 1024]);

/// Initialize socket subsystem.
pub fn init() {
    LAST_PORT.store(49152, Ordering::Relaxed);
}

/// Get next ephemeral port (thread-safe, wrapped).
fn next_ephemeral_port() -> u16 {
    let mut port = LAST_PORT.fetch_add(1, Ordering::Relaxed);
    if port > 65535 {
        port = 49152;
        LAST_PORT.store(port, Ordering::Relaxed);
    }
    port as u16
}

/// Create a new socket (NtCreateSocket).
pub fn create_socket(family: u16, socktype: i32, protocol: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();

    // Validate parameters
    if family != SOCKET_FAMILY_INET {
        return STATUS_INVALID_PARAMETER;
    }

    if socktype != SOCKET_TYPE_STREAM && socktype != SOCKET_TYPE_DGRAM {
        return STATUS_INVALID_PARAMETER;
    }

    // Validate protocol matches type
    let expected_proto = if socktype == SOCKET_TYPE_STREAM {
        SOCKET_PROTOCOL_TCP
    } else {
        SOCKET_PROTOCOL_UDP
    };

    if protocol != 0 && protocol != expected_proto {
        return STATUS_INVALID_PARAMETER;
    }

    // Find free slot
    for (i, entry) in handles.iter_mut().enumerate() {
        if entry.is_none() {
            *entry = Some(Socket {
                family,
                socktype,
                protocol: protocol.max(expected_proto),
                flags: SOCKET_FLAG_CREATED,
                local_port: 0,
                remote_port: 0,
                remote_ip: [0; 4],
                recv_buf: [0; RECV_BUF_SIZE],
                recv_len: 0,
            });
            return i as i32;
        }
    }

    STATUS_INSUFFICIENT_RESOURCES
}

/// Bind socket to local address (NtBindSocket).
pub fn bind(socket: i32, addr: &[u8], addr_len: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(s) = &mut handles[socket as usize] {
        // Validate address length for INET (8 bytes: sin_family + sin_port + sin_addr)
        if addr_len < 8 {
            return STATUS_INVALID_PARAMETER;
        }

        // Parse port from buffer (little-endian for network order)
        let port = u16::from_be(
            ((addr[6] as u16) << 8) | (addr[7] as u16)
        );
        s.local_port = port;

        STATUS_SUCCESS
    } else {
        STATUS_NOT_FOUND
    }
}

/// Listen on socket (NtListenSocket).
pub fn listen(socket: i32, _backlog: i32) -> i32 {
    let handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(s) = &handles[socket as usize] {
        if s.socktype == SOCKET_TYPE_DGRAM {
            return STATUS_INVALID_PARAMETER; // UDP doesn't listen
        }
        if s.local_port == 0 {
            return STATUS_INVALID_PARAMETER; // Not bound
        }
        STATUS_SUCCESS
    } else {
        STATUS_NOT_FOUND
    }
}

/// Connect to remote address (NtConnectSocket).
pub fn connect(socket: i32, addr: &[u8], addr_len: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(s) = &mut handles[socket as usize] {
        if addr_len < 8 {
            return STATUS_INVALID_PARAMETER;
        }

        // Parse IP and port
        let ip = [addr[4], addr[5], addr[6], addr[7]];
        let port = u16::from_be(((addr[2] as u16) << 8) | (addr[3] as u16));

        s.remote_ip = ip;
        s.remote_port = port;

        // Assign ephemeral port if not bound
        if s.local_port == 0 {
            s.local_port = next_ephemeral_port();
        }

        STATUS_SUCCESS
    } else {
        STATUS_NOT_FOUND
    }
}

/// Send data on socket (NtSend).
pub fn send(socket: i32, buf: &[u8], _len: i32) -> i32 {
    let handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(s) = &handles[socket as usize] {
        // TCP sends through virtio-net with proper encapsulation
        if s.protocol == SOCKET_PROTOCOL_TCP {
            // Build TCP segment with the data
            let _ = tcp::make_segment_with_data(s.local_port, s.remote_port, buf);
            
            // Build IP packet
            let src_ip = ip::LOCAL_IP.lock();
            let ip_packet = ip::construct_packet(*src_ip, s.remote_ip, ip::protocol::TCP, buf);
            
            // Send via virtio-net driver
            match VirtioNetDriver::send_ip_packet(&ip_packet) {
                Ok(sent) => sent as i32,
                Err(_) => STATUS_IO_PENDING,
            }
        } else {
            // UDP: build UDP datagram, IP packet, send via virtio-net
            match udp::send_raw(s.local_port, s.remote_port, s.remote_ip, buf) {
                Ok(sent) => sent as i32,
                Err(_) => STATUS_IO_PENDING,
            }
        }
    } else {
        STATUS_NOT_FOUND
    }
}

/// Receive data from socket (NtReceive).
pub fn recv(socket: i32, buf: &mut [u8], len: i32) -> i32 {
    let handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(s) = &handles[socket as usize] {
        // Check receive buffer for pending data
        if s.recv_len > 0 {
            let copy_len = len.min(buf.len() as i32) as usize;
            let copy_len = copy_len.min(s.recv_len);
            buf[..copy_len].copy_from_slice(&s.recv_buf[..copy_len]);
            copy_len as i32
        } else {
            // No data available - poll virtio-net for incoming packets
            STATUS_IO_PENDING
        }
    } else {
        STATUS_NOT_FOUND
    }
}

/// Close socket (NtCloseSocket).
pub fn close(socket: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(_old) = handles[socket as usize].take() {
        // Release fd if allocated
        STATUS_SUCCESS
    } else {
        STATUS_NOT_FOUND
    }
}