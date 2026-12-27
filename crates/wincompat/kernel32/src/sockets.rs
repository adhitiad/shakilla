// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Win32 socket API wrappers around ntdll socket syscalls.
//!
//! Wrappers keep the simple C-facing shape used by samples, but the NT
//! syscalls return NTSTATUS and use out pointers for handles/byte counts.

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtCreateSocket(handle_out: *mut usize, family: u16, socket_type: i32, protocol: i32) -> i32;
    fn NtBindSocket(socket: usize, name: *const u8, name_len: i32) -> i32;
    fn NtListenSocket(socket: usize, backlog: i32) -> i32;
    fn NtConnectSocket(socket: usize, name: *const u8, name_len: i32) -> i32;
    fn NtSend(socket: usize, buf: *const u8, len: i32, sent_out: *mut u32) -> i32;
    fn NtReceive(socket: usize, buf: *mut u8, len: i32, received_out: *mut u32) -> i32;
    fn NtCloseSocket(socket: usize) -> i32;
}

/// Create a socket (Win32 `socket()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn socket(af: i32, socket_type: i32, protocol: i32) -> i32 {
    let mut handle: usize = 0;
    let status = unsafe { NtCreateSocket(&mut handle as *mut usize, af as u16, socket_type, protocol) };
    if status == 0 { handle as i32 } else { status }
}

/// Bind a socket to a local address (Win32 `bind()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn bind(socket: i32, name: *const u8, name_len: i32) -> i32 {
    unsafe { NtBindSocket(socket as usize, name, name_len) }
}

/// Listen for connections on a socket (Win32 `listen()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn listen(socket: i32, backlog: i32) -> i32 {
    unsafe { NtListenSocket(socket as usize, backlog) }
}

/// Connect a socket to a remote address (Win32 `connect()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn connect(socket: i32, name: *const u8, name_len: i32) -> i32 {
    unsafe { NtConnectSocket(socket as usize, name, name_len) }
}

/// Send data on a socket (Win32 `send()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn send(socket: i32, buf: *const u8, len: i32) -> i32 {
    let mut sent: u32 = 0;
    let status = unsafe { NtSend(socket as usize, buf, len, &mut sent as *mut u32) };
    if status == 0 { sent as i32 } else { status }
}

/// Receive data from a socket (Win32 `recv()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn recv(socket: i32, buf: *mut u8, len: i32) -> i32 {
    let mut received: u32 = 0;
    let status = unsafe { NtReceive(socket as usize, buf, len, &mut received as *mut u32) };
    if status == 0 { received as i32 } else { status }
}

/// Close a socket (Win32 `closesocket()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn closesocket(socket: i32) -> i32 {
    unsafe { NtCloseSocket(socket as usize) }
}