// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors

//! TCP connection management implementation.
//!
//! Implements TCP state machine, sliding window, retransmission,
//! and congestion control per RFC 793 and RFC 5681.

use alloc::vec::Vec;

// TCP header structure (20 bytes minimum).
#[repr(C,packed)]
#[allow(dead_code)]
pub struct TcpHeader {
    pub src_port: u16,
    pub dst_port: u16,
    pub seq_num: u32,
    pub ack_num: u32,
    pub data_offset_flags: u16,
    pub window: u16,
    pub checksum: u16,
    pub urgent_ptr: u16,
}

impl TcpHeader {
    #[allow(dead_code)]
    pub const SIZE: usize = 20;
    #[allow(dead_code)]
    pub const FLAG_CWR: u16 = 0x8000;
    #[allow(dead_code)]
    pub const FLAG_ECE: u16 = 0x4000;
    #[allow(dead_code)]
    pub const FLAG_URG: u16 = 0x2000;
    #[allow(dead_code)]
    pub const FLAG_ACK: u16 = 0x1000;
    #[allow(dead_code)]
    pub const FLAG_PSH: u16 = 0x0800;
    #[allow(dead_code)]
    pub const FLAG_RST: u16 = 0x0400;
    #[allow(dead_code)]
    pub const FLAG_SYN: u16 = 0x0200;
    #[allow(dead_code)]
    pub const FLAG_FIN: u16 = 0x0100;

    #[allow(dead_code)]
    pub fn data_offset(&self) -> u8 {
        ((self.data_offset_flags >> 12) & 0x0F) as u8
    }

    #[allow(dead_code)]
    pub fn flags(&self) -> u16 {
        self.data_offset_flags & 0x00FF
    }

    #[allow(dead_code)]
    pub fn is_syn(&self) -> bool {
        (self.flags() & Self::FLAG_SYN) != 0
    }

    #[allow(dead_code)]
    pub fn is_ack(&self) -> bool {
        (self.flags() & Self::FLAG_ACK) != 0
    }

    #[allow(dead_code)]
    pub fn is_fin(&self) -> bool {
        (self.flags() & Self::FLAG_FIN) != 0
    }

    #[allow(dead_code)]
    pub fn is_rst(&self) -> bool {
        (self.flags() & Self::FLAG_RST) != 0
    }

    #[allow(dead_code)]
    pub fn is_psh(&self) -> bool {
        (self.flags() & Self::FLAG_PSH) != 0
    }
}

/// TCP connection states (RFC 793).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TcpState {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    FinWait2,
    TimeWait,
    CloseWait,
    Closing,
}

/// TCP connection control block.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TcpConnection {
    pub state: TcpState,
    pub src_port: u16,
    pub dst_port: u16,
    pub seq_num: u32,
    pub ack_num: u32,
    pub window: u16,
    pub ssthresh: u32, // slow start threshold
    pub cwnd: u32,     // congestion window (in bytes)
    pub dup_acks: u32, // duplicate ACK count
    pub retransmits: u32,
    pub last_ack: u32, // last ACK sent (for fast retransmit)
}

impl TcpConnection {
    #[allow(dead_code)]
    pub fn new_local(local_port: u16, remote_port: u16, iss: u32) -> Self {
        Self {
            state: TcpState::Established,
            src_port: local_port,
            dst_port: remote_port,
            seq_num: iss,
            ack_num: 0,
            window: 65535,
            ssthresh: 65535,
            cwnd: 1,           // RFC 5681: cwnd starts at 1 segment
            dup_acks: 0,
            retransmits: 0,
            last_ack: 0,
        }
    }

    #[allow(dead_code)]
    pub fn new_remote(local_port: u16, remote_port: u16, irs: u32, iss: u32) -> Self {
        Self {
            state: TcpState::SynReceived,
            src_port: local_port,
            dst_port: remote_port,
            seq_num: iss,
            ack_num: irs.wrapping_add(1),
            window: 65535,
            ssthresh: 65535,
            cwnd: 1,
            dup_acks: 0,
            retransmits: 0,
            last_ack: irs,
        }
    }

    /// Calculate next sequence number.
    #[allow(dead_code)]
    pub fn next_seq(&self, len: usize) -> u32 {
        self.seq_num.wrapping_add(len as u32)
    }

    /// Check if we can send data (window check).
    #[allow(dead_code)]
    pub fn can_send(&self, len: usize) -> bool {
        let unacked = self.next_seq(len) as u32 - self.ack_num;
        (self.cwnd as u32 > unacked) && (self.window as u32 > unacked)
    }

    /// Slow start / congestion avoidance (RFC 5681-ish, simplified).
    /// Not wired to RX/TX yet.
    #[allow(dead_code)]
    pub fn ack_received(&mut self, seg_len: usize) {
        let mss = (seg_len as u32).max(1);
        match self.state {
            TcpState::Established => {
                if self.cwnd >= self.ssthresh {
                    // Congestion avoidance: approx +MSS per RTT.
                    self.cwnd = self.cwnd.saturating_add((mss.saturating_mul(mss)) / self.cwnd.max(1));
                } else {
                    // Slow start: +MSS per ACK.
                    self.cwnd = self.cwnd.saturating_add(mss);
                }
            }
            TcpState::SynReceived => {
                self.state = TcpState::Established;
                self.cwnd = mss;
            }
            _ => {}
        }
    }

    /// Fast retransmit: 3 duplicate ACKs trigger retransmit.
    #[allow(dead_code)]
    pub fn dup_ack_received(&mut self, seq: u32) -> bool {
        if seq == self.last_ack {
            self.dup_acks += 1;
            if self.dup_acks >= 3 {
                // Fast retransmit
                self.ssthresh = self.cwnd / 2;
                self.cwnd = 1;
                return true; // indicates retransmit should happen
            }
        } else {
            self.dup_acks = 0;
            self.last_ack = seq;
        }
        false
    }

    /// Enter slow start after timeout or congestion.
    #[allow(dead_code)]
    pub fn enter_slow_start(&mut self) {
        self.ssthresh = self.cwnd / 2;
        self.ssthresh = self.ssthresh.max(1);
        self.cwnd = 1;
        self.dup_acks = 0;
        self.retransmits += 1;
    }

    /// Close connection gracefully.
    #[allow(dead_code)]
    pub fn close(&mut self) {
        match self.state {
            TcpState::Established | TcpState::CloseWait => {
                self.state = TcpState::FinWait1;
            }
            _ => {}
        }
    }
}

/// Connection tracking and lookup.
#[allow(dead_code)]
pub struct TcpConnectionTable {
    connections: [Option<TcpConnection>; 64],
}

#[allow(dead_code)]
impl TcpConnectionTable {
    pub const fn new() -> Self {
        Self {
            connections: [None; 64],
        }
    }

    /// Look up connection by port pair.
    #[allow(dead_code)]
    pub fn lookup(&mut self, local_port: u16, remote_port: u16) -> Option<&mut TcpConnection> {
        for conn in self.connections.iter_mut() {
            if let Some(c) = conn {
                if c.src_port == local_port && c.dst_port == remote_port {
                    return Some(c);
                }
            }
        }
        None
    }

    /// Create a new outgoing connection.
    #[allow(dead_code)]
    pub fn connect(&mut self, local_port: u16, remote_port: u16, iss: u32) -> Option<&mut TcpConnection> {
        for conn in self.connections.iter_mut() {
            if conn.is_none() {
                *conn = Some(TcpConnection::new_local(local_port, remote_port, iss));
                return conn.as_mut();
            }
        }
        None
    }

    /// Accept an incoming connection (SYN received).
    #[allow(dead_code)]
    pub fn accept(&mut self, local_port: u16, remote_port: u16, irs: u32, iss: u32) -> Option<&mut TcpConnection> {
        for conn in self.connections.iter_mut() {
            if conn.is_none() {
                *conn = Some(TcpConnection::new_remote(local_port, remote_port, irs, iss));
                return conn.as_mut();
            }
        }
        None
    }

    /// Remove a closed connection.
    #[allow(dead_code)]
    pub fn close(&mut self, local_port: u16, remote_port: u16) {
        for conn in self.connections.iter_mut() {
            if let Some(c) = conn {
                if c.src_port == local_port && c.dst_port == remote_port {
                    *conn = None;
                    return;
                }
            }
        }
    }
}

static mut CONNECTION_TABLE: Option<TcpConnectionTable> = None;

/// Initialize the TCP layer.
pub fn init() {
    unsafe {
        CONNECTION_TABLE = Some(TcpConnectionTable::new());
    }
}

/// Process incoming TCP segment.
#[allow(dead_code)]
pub fn process_segment(
    header: &TcpHeader,
    payload: &[u8],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
) -> Option<(Vec<u8>, bool)> {
    // Returns (response_payload, should_ack)
    // For now, placeholder implementation
    let _ = (header, payload, src_ip, dst_ip);
    None
}

/// Create TCP SYN segment for outgoing connection.
#[allow(dead_code)]
pub fn make_syn(local_port: u16, remote_port: u16, iss: u32, window: u16) -> Vec<u8> {
    let mut seg = alloc::vec![0u8; TcpHeader::SIZE];
    let header = seg.as_mut_ptr() as *mut TcpHeader;
    unsafe {
        (*header).src_port = u16::from_be(local_port);
        (*header).dst_port = u16::from_be(remote_port);
        (*header).seq_num = u32::from_be(iss);
        (*header).ack_num = 0;
        (*header).data_offset_flags = (5 << 12) | TcpHeader::FLAG_SYN;
        (*header).window = u16::from_be(window);
        (*header).checksum = 0;
        (*header).urgent_ptr = 0;
    }
    seg
}

/// Create TCP ACK segment.
#[allow(dead_code)]
pub fn make_ack(local_port: u16, remote_port: u16, seq: u32, ack: u32, window: u16) -> Vec<u8> {
    let mut seg = alloc::vec![0u8; TcpHeader::SIZE];
    let header = seg.as_mut_ptr() as *mut TcpHeader;
    unsafe {
        (*header).src_port = u16::from_be(local_port);
        (*header).dst_port = u16::from_be(remote_port);
        (*header).seq_num = u32::from_be(seq);
        (*header).ack_num = u32::from_be(ack);
        (*header).data_offset_flags = (5 << 12) | TcpHeader::FLAG_ACK;
        (*header).window = u16::from_be(window);
        (*header).checksum = 0;
        (*header).urgent_ptr = 0;
    }
    seg
}

/// Create TCP segment with payload data for socket send.
///
/// Kept for the future TCP implementation (connection state, handshake,
/// sequence numbers). Not yet wired into the socket layer; TCP sends return
/// `STATUS_NOT_SUPPORTED` until then.
#[allow(dead_code)]
pub fn make_segment_with_data(local_port: u16, remote_port: u16, data: &[u8]) -> alloc::vec::Vec<u8> {
    let header_size = TcpHeader::SIZE;
    let mut seg = alloc::vec![0u8; header_size + data.len()];
    
    let header = seg.as_mut_ptr() as *mut TcpHeader;
    unsafe {
        (*header).src_port = u16::from_be(local_port);
        (*header).dst_port = u16::from_be(remote_port);
        (*header).seq_num = 0; // Will be set by connection state
        (*header).ack_num = 0;
        (*header).data_offset_flags = (5 << 12) | TcpHeader::FLAG_ACK | TcpHeader::FLAG_PSH;
        (*header).window = 65535;
        (*header).checksum = 0;
        (*header).urgent_ptr = 0;
    }
    
    // Copy data after header
    seg[header_size..].copy_from_slice(data);
    seg
}