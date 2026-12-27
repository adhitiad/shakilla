// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Socket API syscall handlers.
//!
//! Socket handles are process-owned handle table entries (`Handle::Socket`).
//! Syscalls return NTSTATUS; create/recv/send use out pointers for handles and
//! byte counts so status and values are not mixed.

use super::super::net::socket;
use super::{handles as ht, user, Outcome, ProcessState, SyscallFrame};
use shakilla_abi::*;

fn socket_id(state: &ProcessState, handle: u64) -> Result<u32, i32> {
    match ht::get(&state.handles, handle as usize) {
        Some(ht::Handle::Socket(id)) => Ok(*id),
        Some(_) | None => Err(STATUS_INVALID_HANDLE),
    }
}

const MAX_SOCKETS_PER_PROCESS: usize = 64;

fn socket_count(state: &ProcessState) -> usize {
    ht::count_sockets(&state.handles)
}

/// NtCreateSocket(SocketHandleOut, Family, Type, Protocol) -> NTSTATUS
pub fn create_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let out_ptr = frame.r10;
    let family = frame.rdx as u16;
    let socktype = frame.r8 as i32;
    let protocol = frame.r9 as i32;
    if let Err(status) = user::check_range(&state.space, out_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if socket_count(state) >= MAX_SOCKETS_PER_PROCESS {
        return Outcome::Status(STATUS_NO_MEMORY);
    }
    let id = match socket::create_socket(family, socktype, protocol) {
        Ok(id) => id,
        Err(status) => return Outcome::Status(status),
    };
    let handle = match ht::allocate(&mut state.handles) {
        Some(handle) => handle,
        None => {
            let _ = socket::close(id);
            return Outcome::Status(STATUS_NO_MEMORY);
        }
    };
    if !ht::set(&mut state.handles, handle, ht::Handle::Socket(id)) {
        let _ = socket::close(id);
        return Outcome::Status(STATUS_NO_MEMORY);
    }
    if let Err(status) = user::write_u64(&state.space, out_ptr, handle as u64) {
        ht::remove(&mut state.handles, handle);
        let _ = socket::close(id);
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// NtBindSocket(SocketHandle, Addr, AddrLen) -> NTSTATUS
pub fn bind_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let socket = match socket_id(state, frame.r10) {
        Ok(id) => id,
        Err(status) => return Outcome::Status(status),
    };
    let addr_ptr = frame.rdx;
    let addr_len = frame.r8 as i32;
    if addr_len <= 0 || addr_len > 256 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, addr_ptr, addr_len as usize, false) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; addr_len as usize];
    if let Err(status) = user::copy_from_user(&state.space, addr_ptr, &mut buf) {
        return Outcome::Status(status);
    }
    Outcome::Status(socket::bind(socket, &buf, addr_len))
}

/// NtListenSocket(SocketHandle, Backlog) -> NTSTATUS
pub fn listen_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let socket = match socket_id(state, frame.r10) {
        Ok(id) => id,
        Err(status) => return Outcome::Status(status),
    };
    Outcome::Status(socket::listen(socket, frame.rdx as i32))
}

/// NtConnectSocket(SocketHandle, Addr, AddrLen) -> NTSTATUS
pub fn connect_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let socket = match socket_id(state, frame.r10) {
        Ok(id) => id,
        Err(status) => return Outcome::Status(status),
    };
    let addr_ptr = frame.rdx;
    let addr_len = frame.r8 as i32;
    if addr_len <= 0 || addr_len > 256 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, addr_ptr, addr_len as usize, false) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; addr_len as usize];
    if let Err(status) = user::copy_from_user(&state.space, addr_ptr, &mut buf) {
        return Outcome::Status(status);
    }
    Outcome::Status(socket::connect(socket, &buf, addr_len))
}

/// NtSend(SocketHandle, Buf, Len, BytesSentOut) -> NTSTATUS
pub fn send(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let socket = match socket_id(state, frame.r10) {
        Ok(id) => id,
        Err(status) => return Outcome::Status(status),
    };
    let buf_ptr = frame.rdx;
    let len = frame.r8 as i32;
    let out_ptr = frame.r9;
    if len <= 0 || len > 65536 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, out_ptr, 4, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, buf_ptr, len as usize, false) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; len as usize];
    if let Err(status) = user::copy_from_user(&state.space, buf_ptr, &mut buf) {
        return Outcome::Status(status);
    }
    let sent = match socket::send(socket, &buf, len) {
        Ok(sent) => sent,
        Err(status) => return Outcome::Status(status),
    };
    if let Err(status) = user::write_u32(&state.space, out_ptr, sent as u32) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// NtReceive(SocketHandle, Buf, Len, BytesReceivedOut) -> NTSTATUS
pub fn receive(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let socket = match socket_id(state, frame.r10) {
        Ok(id) => id,
        Err(status) => return Outcome::Status(status),
    };
    let buf_ptr = frame.rdx;
    let len = frame.r8 as i32;
    let out_ptr = frame.r9;
    if len <= 0 || len > 65536 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, out_ptr, 4, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, buf_ptr, len as usize, true) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; len as usize];
    let received = match socket::recv(socket, &mut buf, len) {
        Ok(received) => received,
        Err(status) => return Outcome::Status(status),
    };
    if let Err(status) = user::copy_to_user(&state.space, buf_ptr, &buf[..received as usize]) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::write_u32(&state.space, out_ptr, received as u32) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}

/// NtCloseSocket(SocketHandle) -> NTSTATUS
pub fn close_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    match ht::remove(&mut state.handles, handle) {
        Some(ht::Handle::Socket(id)) => Outcome::Status(socket::close(id)),
        Some(_) => Outcome::Status(STATUS_INVALID_HANDLE),
        None => Outcome::Status(STATUS_INVALID_HANDLE),
    }
}
