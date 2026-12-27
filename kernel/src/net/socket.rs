// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Socket API layer for the networking stack.
//!
//! Minimal socket syscalls. TCP has loopback-only connect/send/recv (no real
//! wire RX/TX, no retransmit/timer). UDP send is best-effort via virtio-net.

use super::udp;
use alloc::collections::VecDeque;
use shakilla_abi::*;
use core::sync::atomic::{AtomicU32, Ordering};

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

const STATUS_SUCCESS: i32 = 0;
const STATUS_INVALID_PARAMETER: i32 = -1073741811; // 0xC000000D
const STATUS_INSUFFICIENT_RESOURCES: i32 = -1073741670; // 0xC000009A
const STATUS_IO_PENDING: i32 = -1073741824; // 0xC00000D8
const STATUS_ADDRESS_ALREADY_ASSOCIATED: i32 = -1073741612; // 0xC00000D4
const STATUS_CONNECTION_REFUSED: i32 = -1073741258; // 0xC0000236

const RX_CAP: usize = 64 * 1024;
static LAST_PORT: AtomicU32 = AtomicU32::new(49152);

#[derive(Clone, Copy, PartialEq, Eq)]
enum TcpState {
    Closed,
    Listen,
    Established,
}

pub struct Socket {
    #[allow(dead_code)]
    pub family: u16,
    pub socktype: i32,
    pub protocol: i32,
    pub local_port: u16,
    pub remote_port: u16,
    pub remote_ip: [u8; 4],
    pub bound: bool,
    pub connected: bool,
    pub listening: bool,
    tcp_state: TcpState,
    peer: Option<u32>,
    rx: VecDeque<u8>,
}

static SOCKET_HANDLES: spin::Mutex<[Option<Socket>; 1024]> = spin::Mutex::new([const { None }; 1024]);

pub fn init() {
    LAST_PORT.store(49152, Ordering::Relaxed);
}

fn next_ephemeral_port() -> u16 {
    let mut port = LAST_PORT.fetch_add(1, Ordering::Relaxed);
    if port > 65535 {
        port = 49152;
        LAST_PORT.store(port + 1, Ordering::Relaxed);
    }
    port as u16
}

fn parse_ipv4_sockaddr(addr: &[u8], addr_len: i32) -> Result<(u16, [u8; 4], u16), i32> {
    if addr_len < 8 || addr.len() < 8 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let family = u16::from_le_bytes([addr[0], addr[1]]);
    if family != SOCKET_FAMILY_INET {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let port = u16::from_be_bytes([addr[2], addr[3]]);
    let ip = [addr[4], addr[5], addr[6], addr[7]];
    Ok((family, ip, port))
}

pub fn create_socket(family: u16, socktype: i32, protocol: i32) -> Result<u32, i32> {
    let mut handles = SOCKET_HANDLES.lock();
    if family != SOCKET_FAMILY_INET {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if socktype != SOCKET_TYPE_STREAM && socktype != SOCKET_TYPE_DGRAM {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let expected_proto = if socktype == SOCKET_TYPE_STREAM { SOCKET_PROTOCOL_TCP } else { SOCKET_PROTOCOL_UDP };
    if protocol != 0 && protocol != expected_proto {
        return Err(STATUS_INVALID_PARAMETER);
    }
    for (i, entry) in handles.iter_mut().enumerate() {
        if entry.is_none() {
            *entry = Some(Socket {
                family,
                socktype,
                protocol: if protocol == 0 { expected_proto } else { protocol },
                local_port: 0,
                remote_port: 0,
                remote_ip: [0; 4],
                bound: false,
                connected: false,
                listening: false,
                tcp_state: TcpState::Closed,
                peer: None,
                rx: VecDeque::new(),
            });
            return Ok(i as u32);
        }
    }
    Err(STATUS_INSUFFICIENT_RESOURCES)
}

pub fn bind(socket: u32, addr: &[u8], addr_len: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();
    let (_family, _ip, port) = match parse_ipv4_sockaddr(addr, addr_len) {
        Ok(v) => v,
        Err(status) => return status,
    };
    if port == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let proto = {
        let Some(s) = handles.get(socket as usize).and_then(|s| s.as_ref()) else {
            return STATUS_INVALID_HANDLE;
        };
        if s.bound || s.listening {
            return STATUS_ADDRESS_ALREADY_ASSOCIATED;
        }
        s.protocol
    };
    let conflict = handles.iter().any(|e| e.as_ref().is_some_and(|s| s.bound && s.local_port == port && s.protocol == proto));
    if conflict {
        return STATUS_ADDRESS_ALREADY_ASSOCIATED;
    }
    let Some(s) = handles.get_mut(socket as usize).and_then(|s| s.as_mut()) else {
        return STATUS_INVALID_HANDLE;
    };
    s.local_port = port;
    s.bound = true;
    STATUS_SUCCESS
}

pub fn listen(socket: u32, _backlog: i32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();
    let Some(s) = handles.get_mut(socket as usize).and_then(|s| s.as_mut()) else {
        return STATUS_INVALID_HANDLE;
    };
    if s.socktype != SOCKET_TYPE_STREAM || s.protocol != SOCKET_PROTOCOL_TCP {
        return STATUS_NOT_SUPPORTED;
    }
    if !s.bound || s.local_port == 0 || s.connected {
        return STATUS_INVALID_PARAMETER;
    }
    s.listening = true;
    s.tcp_state = TcpState::Listen;
    STATUS_SUCCESS
}

pub fn connect(socket: u32, addr: &[u8], addr_len: i32) -> i32 {
    let (_family, ip, port) = match parse_ipv4_sockaddr(addr, addr_len) {
        Ok(v) => v,
        Err(status) => return status,
    };
    if port == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut handles = SOCKET_HANDLES.lock();
    // TCP loopback minimal: connect to a listening local socket on same port.
    let mut listener: Option<u32> = None;
    {
        let Some(s) = handles.get(socket as usize).and_then(|s| s.as_ref()) else {
            return STATUS_INVALID_HANDLE;
        };
        if s.listening { return STATUS_INVALID_PARAMETER; }
        if s.protocol == SOCKET_PROTOCOL_TCP {
            let loopback = ip == [127, 0, 0, 1] || ip == [0, 0, 0, 0] || ip == [1, 0, 0, 127];
            if loopback {
                for (i, e) in handles.iter().enumerate() {
                    if i as u32 == socket { continue; }
                    if let Some(ls) = e {
                        if ls.listening && ls.local_port == port && ls.protocol == SOCKET_PROTOCOL_TCP {
                            listener = Some(i as u32);
                            break;
                        }
                    }
                }
            }
            if listener.is_none() {
                return STATUS_CONNECTION_REFUSED;
            }
        }
    }
    if let Some(ls_id) = listener {
        let local_port = next_ephemeral_port();
        if let Some(s) = handles.get_mut(socket as usize).and_then(|s| s.as_mut()) {
            s.remote_ip = [127, 0, 0, 1];
            s.remote_port = port;
            s.local_port = local_port;
            s.bound = true;
            s.connected = true;
            s.tcp_state = TcpState::Established;
            s.peer = Some(ls_id);
        }
        if let Some(ls) = handles.get_mut(ls_id as usize).and_then(|s| s.as_mut()) {
            ls.remote_ip = [127, 0, 0, 1];
            ls.remote_port = local_port;
            ls.connected = true;
            ls.listening = false;
            ls.tcp_state = TcpState::Established;
            ls.peer = Some(socket);
        }
        return STATUS_SUCCESS;
    }
    let Some(s) = handles.get_mut(socket as usize).and_then(|s| s.as_mut()) else {
        return STATUS_INVALID_HANDLE;
    };
    if s.protocol == SOCKET_PROTOCOL_TCP {
        return STATUS_NOT_SUPPORTED;
    }
    s.remote_ip = ip;
    s.remote_port = port;
    if s.local_port == 0 {
        s.local_port = next_ephemeral_port();
        s.bound = true;
    }
    s.connected = true;
    STATUS_SUCCESS
}

pub fn send(socket: u32, buf: &[u8], _len: i32) -> Result<i32, i32> {
    let mut handles = SOCKET_HANDLES.lock();
    let (proto, connected, remote_port, remote_ip, local_port, peer) = {
        let Some(s) = handles.get(socket as usize).and_then(|s| s.as_ref()) else {
            return Err(STATUS_INVALID_HANDLE);
        };
        (s.protocol, s.connected, s.remote_port, s.remote_ip, s.local_port, s.peer)
    };
    if proto == SOCKET_PROTOCOL_TCP {
        if !connected { return Err(STATUS_INVALID_PARAMETER); }
        let Some(peer_id) = peer else { return Err(STATUS_INVALID_PARAMETER); };
        let Some(peer_sock) = handles.get_mut(peer_id as usize).and_then(|s| s.as_mut()) else {
            return Err(STATUS_CONNECTION_REFUSED);
        };
        if peer_sock.rx.len() + buf.len() > RX_CAP { return Err(STATUS_IO_PENDING); }
        peer_sock.rx.extend(buf.iter().copied());
        return Ok(buf.len() as i32);
    }
    if !connected || remote_port == 0 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    match udp::send_raw(local_port, remote_port, remote_ip, buf) {
        Ok(sent) => Ok(sent as i32),
        Err(_) => Err(STATUS_IO_PENDING),
    }
}

pub fn recv(socket: u32, buf: &mut [u8], _len: i32) -> Result<i32, i32> {
    let mut handles = SOCKET_HANDLES.lock();
    let Some(s) = handles.get_mut(socket as usize).and_then(|s| s.as_mut()) else {
        return Err(STATUS_INVALID_HANDLE);
    };
    if !s.bound && !s.connected {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if s.rx.is_empty() {
        return Err(STATUS_IO_PENDING);
    }
    let n = core::cmp::min(buf.len(), s.rx.len());
    for i in 0..n {
        buf[i] = s.rx.pop_front().unwrap_or(0);
    }
    Ok(n as i32)
}

pub fn close(socket: u32) -> i32 {
    let mut handles = SOCKET_HANDLES.lock();
    let peer = {
        let Some(slot) = handles.get_mut(socket as usize) else { return STATUS_INVALID_HANDLE; };
        let Some(s) = slot.as_ref() else { return STATUS_INVALID_HANDLE; };
        s.peer
    };
    if let Some(peer_id) = peer {
        if let Some(Some(ps)) = handles.get_mut(peer_id as usize) {
            ps.peer = None;
            ps.connected = false;
            ps.tcp_state = TcpState::Closed;
        }
    }
    let Some(slot) = handles.get_mut(socket as usize) else { return STATUS_INVALID_HANDLE; };
    if slot.take().is_some() { STATUS_SUCCESS } else { STATUS_INVALID_HANDLE }
}
