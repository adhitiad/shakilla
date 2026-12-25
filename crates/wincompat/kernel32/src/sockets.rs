// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! Win32 socket API wrappers around ntdll socket syscalls.

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtCreateSocket(family: u16, socket_type: i32, protocol: i32) -> i32;
    fn NtBindSocket(socket: i32, name: *const u8, name_len: i32) -> i32;
    fn NtListenSocket(socket: i32, backlog: i32) -> i32;
    fn NtConnectSocket(socket: i32, name: *const u8, name_len: i32) -> i32;
    fn NtSend(socket: i32, buf: *const u8, len: i32) -> i32;
    fn NtReceive(socket: i32, buf: *mut u8, len: i32) -> i32;
    fn NtCloseSocket(socket: i32) -> i32;
}

/// Create a socket (Win32 `socket()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn socket(af: i32, socket_type: i32, protocol: i32) -> i32 {
    unsafe { NtCreateSocket(af as u16, socket_type, protocol) }
}

/// Bind a socket to a local address (Win32 `bind()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn bind(socket: i32, name: *const u8, name_len: i32) -> i32 {
    unsafe { NtBindSocket(socket, name, name_len) }
}

/// Listen for connections on a socket (Win32 `listen()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn listen(socket: i32, backlog: i32) -> i32 {
    unsafe { NtListenSocket(socket, backlog) }
}

/// Connect a socket to a remote address (Win32 `connect()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn connect(socket: i32, name: *const u8, name_len: i32) -> i32 {
    unsafe { NtConnectSocket(socket, name, name_len) }
}

/// Send data on a socket (Win32 `send()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn send(socket: i32, buf: *const u8, len: i32) -> i32 {
    unsafe { NtSend(socket, buf, len) }
}

/// Receive data from a socket (Win32 `recv()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn recv(socket: i32, buf: *mut u8, len: i32) -> i32 {
    unsafe { NtReceive(socket, buf, len) }
}

/// Close a socket (Win32 `closesocket()` wrapper).
#[unsafe(no_mangle)]
pub extern "system" fn closesocket(socket: i32) -> i32 {
    unsafe { NtCloseSocket(socket) }
}