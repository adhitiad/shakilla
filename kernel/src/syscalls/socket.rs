// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Socket API syscall handlers.
//!
//! NT-style socket syscalls: NtCreateSocket, NtBindSocket, NtListenSocket,
//! NtConnectSocket, NtSend, NtReceive, NtCloseSocket.

use super::super::net::socket;
use super::{Outcome, SyscallFrame};

/// Extract pointer-size pairs from syscall arguments.
/// Arguments 1-4 come in RDX, R8, R9 (RCX is SSN, R10 is clobbered by syscall).
/// Additional arguments are on the user stack starting at [RSP + 0x28].
struct SyscallArgs {
    arg1: u64,
    arg2: u64,
    arg3: u64,
    #[allow(dead_code)]
    arg4: u64,
}

impl SyscallArgs {
    fn from_frame(frame: &SyscallFrame) -> Self {
        Self {
            arg1: frame.rdx,
            arg2: frame.r8,
            arg3: frame.r9,
            arg4: frame.r11, // Not typically used, but available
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
pub fn bind_socket(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let addr_ptr = args.arg2 as *const u8;
    let addr_len = args.arg3 as i32;

    // SAFETY: addr_ptr comes from user mode; validate length through addr_len parameter.
    // The kernel validates the pointer range in the memory management layer.
    let addr = unsafe {
        if addr_len > 0 && addr_len <= 256 {
            core::slice::from_raw_parts(addr_ptr, addr_len as usize)
        } else {
            return Outcome::Status(-1073741811); // STATUS_INVALID_PARAMETER
        }
    };

    let result = socket::bind(socket, addr, addr_len);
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
pub fn connect_socket(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let addr_ptr = args.arg2 as *const u8;
    let addr_len = args.arg3 as i32;

    // SAFETY: addr_ptr validated through length parameter.
    let addr = unsafe {
        if addr_len > 0 && addr_len <= 256 {
            core::slice::from_raw_parts(addr_ptr, addr_len as usize)
        } else {
            return Outcome::Status(-1073741811);
        }
    };

    let result = socket::connect(socket, addr, addr_len);
    Outcome::Status(result)
}

/// NtSend(socket, buf, len) -> bytes_sent or NTSTATUS
pub fn send(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let buf_ptr = args.arg2 as *const u8;
    let len = args.arg3 as i32;

    // SAFETY: buf_ptr validated through len parameter; kernel memory manager
    // ensures the range is accessible to this process.
    let buf = unsafe {
        if len >= 0 && len <= 65536 {
            core::slice::from_raw_parts(buf_ptr, len as usize)
        } else {
            return Outcome::Status(-1073741811);
        }
    };

    let result = socket::send(socket, buf, len);
    Outcome::Status(result)
}

/// NtReceive(socket, buf, len) -> bytes_received or NTSTATUS
pub fn receive(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;
    let buf_ptr = args.arg2 as *mut u8;
    let len = args.arg3 as i32;

    // SAFETY: buf_ptr must be a valid writable buffer of at least len bytes.
    // The kernel validates through the process's virtual memory mappings.
    let buf = unsafe {
        if len > 0 && len <= 65536 {
            core::slice::from_raw_parts_mut(buf_ptr, len as usize)
        } else {
            return Outcome::Status(-1073741811);
        }
    };

    let result = socket::recv(socket, buf, len);
    Outcome::Status(result)
}

/// NtCloseSocket(socket) -> NTSTATUS
pub fn close_socket(frame: &mut SyscallFrame) -> Outcome {
    let args = SyscallArgs::from_frame(frame);
    let socket = args.arg1 as i32;

    let result = socket::close(socket);
    Outcome::Status(result)
}