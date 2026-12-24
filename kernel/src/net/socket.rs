// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Socket API layer for the networking stack.
//!
//! Provides NT-style socket syscalls: NtCreateSocket, NtSend, NtReceive, etc.

const SOCKET_FAMILY_INET: u16 = 2;
const SOCKET_TYPE_STREAM: i32 = 1;
const SOCKET_TYPE_DGRAM: i32 = 2;
const SOCKET_PROTOCOL_TCP: i32 = 6;
const SOCKET_PROTOCOL_UDP: i32 = 17;

const SOCKET_FLAG_CREATED: u32 = 0x0001;

/// NTSTATUS error codes.
const STATUS_SUCCESS: i32 = 0;
const STATUS_INVALID_PARAMETER: i32 = -1073741811; // 0xC000000D
const STATUS_NOT_FOUND: i32 = -1073741804; // 0xC0000014
const STATUS_INSUFFICIENT_RESOURCES: i32 = -1073741670; // 0xC000009A

/// Socket handle structure.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Socket {
    pub family: u16,
    pub socktype: i32,
    pub protocol: i32,
    pub flags: u32,
    pub fd: i32,  // File descriptor for the underlying device
}

static SOCKET_HANDLES: spin::Mutex<[Option<Socket>; 1024]> = spin::Mutex::new([None; 1024]);

/// Initialize socket subsystem.
pub fn init() {
    // Initialize socket handle table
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

    // Find free slot
    for (i, entry) in handles.iter_mut().enumerate() {
        if entry.is_none() {
            *entry = Some(Socket {
                family,
                socktype,
                protocol,
                flags: SOCKET_FLAG_CREATED,
                fd: -1,
            });
            return i as i32;  // Return socket handle
        }
    }

    STATUS_INSUFFICIENT_RESOURCES
}

/// Bind socket to local address (NtBindSocket).
pub fn bind(socket: i32, _addr: &[u8], addr_len: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(_s) = &mut handles[socket as usize] {
        // Validate address length for INET
        if addr_len < 8 {  // minimum: sa_family + port
            return STATUS_INVALID_PARAMETER;
        }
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

    if let Some(_s) = &handles[socket as usize] {
        if _s.socktype == SOCKET_TYPE_DGRAM {
            return STATUS_INVALID_PARAMETER;  // UDP doesn't listen
        }
        STATUS_SUCCESS
    } else {
        STATUS_NOT_FOUND
    }
}

/// Send data on socket (NtSend).
pub fn send(socket: i32, buf: &[u8], len: i32) -> i32 {
    let handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(_s) = &handles[socket as usize] {
        if len < 0 || len as usize > buf.len() {
            return STATUS_INVALID_PARAMETER;
        }

        // For TCP: send data through virtio-net
        // For UDP: encapsulate in UDP datagram and send through virtio-net
        len as i32
    } else {
        STATUS_NOT_FOUND
    }
}

/// Receive data from socket (NtReceive).
pub fn recv(socket: i32, _buf: &mut [u8], _len: i32) -> i32 {
    let handles = SOCKET_HANDLES.lock();

    if socket < 0 || socket as usize >= handles.len() {
        return STATUS_INVALID_PARAMETER;
    }

    if let Some(_s) = &handles[socket as usize] {
        // For TCP: wait for incoming data, copy to buffer
        // For UDP: get next datagram from receive queue
        // Return 0 for non-blocking socket with no data
        0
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
        // Close underlying device
        STATUS_SUCCESS
    } else {
        STATUS_NOT_FOUND
    }
}