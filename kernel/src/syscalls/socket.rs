// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Socket API syscall handlers.
//!
//! NT-style socket syscalls: NtCreateSocket, NtBindSocket, NtListenSocket,
//! NtConnectSocket, NtSend, NtReceive, NtCloseSocket.

use super::super::net::socket;
use super::{user, Outcome, ProcessState, SyscallFrame};
use shakilla_abi::*;

/// Extract pointer-size pairs from syscall arguments.
/// Windows x64 syscall ABI: RAX = SSN, R10 = arg1, RDX = arg2, R8 = arg3,
/// R9 = arg4. Args 5+ are on the user stack at [RSP + 0x28].
struct SyscallArgs {
    arg1: u64,
    arg2: u64,
    arg3: u64,
    #[allow(dead_code)] // Reserved for args 4+; kept for ABI symmetry.
    _arg4: u64,
}

impl SyscallArgs {
    fn from_frame(frame: &SyscallFrame) -> Self {
        Self {
            arg1: frame.r10,
            arg2: frame.rdx,
            arg3: frame.r8,
            _arg4: frame.r9,
        }
    }
}

/// NtCreateSocket(family, socktype, protocol) -> socket_handle
pub fn create_socket(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let family = args.arg1 as u16;
    let socktype = args.arg2 as i32;
    let protocol = args.arg3 as i32;

    let result = socket::create_socket(family, socktype, protocol);
    Outcome::Status(result)
}

/// NtBindSocket(socket, addr, addr_len) -> NTSTATUS
pub fn bind_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let addr_ptr = args.arg2 as u64;
    let addr_len = args.arg3 as i32;

    if addr_len <= 0 || addr_len > 256 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // Validate the user buffer before dereferencing it in ring 0.
    if let Err(status) = user::check_range(&state.space, addr_ptr, addr_len as usize, false) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; addr_len as usize];
    if state.space.read_bytes(addr_ptr, &mut buf).is_err() {
        return Outcome::Status(STATUS_ACCESS_VIOLATION);
    }

    let result = socket::bind(socket, &buf, addr_len);
    Outcome::Status(result)
}

/// NtListenSocket(socket, backlog) -> NTSTATUS
pub fn listen_socket(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let backlog = args.arg2 as i32;

    let result = socket::listen(socket, backlog);
    Outcome::Status(result)
}

/// NtConnectSocket(socket, addr, addr_len) -> NTSTATUS
pub fn connect_socket(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let addr_ptr = args.arg2 as u64;
    let addr_len = args.arg3 as i32;

    if addr_len <= 0 || addr_len > 256 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) = user::check_range(&state.space, addr_ptr, addr_len as usize, false) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; addr_len as usize];
    if state.space.read_bytes(addr_ptr, &mut buf).is_err() {
        return Outcome::Status(STATUS_ACCESS_VIOLATION);
    }

    let result = socket::connect(socket, &buf, addr_len);
    Outcome::Status(result)
}

/// NtSend(socket, buf, len) -> bytes_sent or NTSTATUS
pub fn send(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let buf_ptr = args.arg2 as u64;
    let len = args.arg3 as i32;

    if len <= 0 || len > 65536 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // Validate and copy the user buffer into kernel memory before the net
    // layer touches it — never dereference a user pointer in ring 0.
    if let Err(status) = user::check_range(&state.space, buf_ptr, len as usize, false) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; len as usize];
    if state.space.read_bytes(buf_ptr, &mut buf).is_err() {
        return Outcome::Status(STATUS_ACCESS_VIOLATION);
    }

    let result = socket::send(socket, &buf, len);
    Outcome::Status(result)
}

/// NtReceive(socket, buf, len) -> bytes_received or NTSTATUS
pub fn receive(state: &mut ProcessState, frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let buf_ptr = args.arg2 as u64;
    let len = args.arg3 as i32;

    if len <= 0 || len > 65536 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    // Validate the user buffer is writable, then stage through a kernel
    // buffer so the net layer never writes through a raw user pointer.
    if let Err(status) = user::check_range(&state.space, buf_ptr, len as usize, true) {
        return Outcome::Status(status);
    }
    let mut buf = alloc::vec![0u8; len as usize];
    let result = socket::recv(socket, &mut buf, len);
    if result > 0 {
        if state.space.write_bytes(buf_ptr, &buf[..result as usize]).is_err() {
            return Outcome::Status(STATUS_ACCESS_VIOLATION);
        }
    }
    Outcome::Status(result)
}

/// NtCloseSocket(socket) -> NTSTATUS
pub fn close_socket(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;

    let result = socket::close(socket);
    Outcome::Status(result)
}
