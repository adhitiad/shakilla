// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Device slots: slot/EP0 context layout, root hub port operations and the
//! Enable Slot / Address Device commands.
//!
//! Context layouts follow the xHCI 1.0 specification, section 6.2 (32-byte
//! contexts, which is what QEMU's `qemu-xhci` implements). The Address
//! Device input context is: input control dwords `{0, 3}` at +0, the slot
//! context at +32 and the EP0 context at +64. The controller writes the
//! output slot context to `DCBAAP + 8*slot` and the output EP0 context to
//! `+32` inside it.

use super::regs;
use super::ring::{self, TrbRing};

/// Number of tracked slots. QEMU reports 8; the table caps at 16 so a
/// controller advertising more slots still works for the first devices.
pub const MAX_TRACKED_SLOTS: usize = 16;

/// Slot state values (slot context dev_state bits 31:27).
pub const SLOT_STATE_DEFAULT: u32 = 1;
pub const SLOT_STATE_ADDRESSED: u32 = 2;
#[allow(dead_code)]
pub const SLOT_STATE_CONFIGURED: u32 = 3;

/// EP0 endpoint type value (EP context ep_info2 bits 5:3).
pub const EP_TYPE_CONTROL: u32 = 4;
/// Interrupt IN endpoint type value (EP context ep_info2 bits 5:3).
pub const EP_TYPE_INTERRUPT_IN: u32 = 7;
/// EP state: running (EP context ep_info bits 2:0).
pub const EP_STATE_RUNNING: u32 = 1;

/// One allocated device slot.
pub struct SlotInfo {
    /// Slot id assigned by the controller (1..=max_slots); 0 means empty.
    pub slot_id: u8,
    /// Root hub port register index (0-based) the device sits on.
    pub port: u8,
    /// Device Speed value taken from PORTSC at address time.
    pub speed: u32,
    /// True once an Address Device command succeeded (with or without BSR):
    /// the controller has an EP0 context for this slot, so EP0 control
    /// transfers work. After a BSR address the device is still at USB address
    /// 0; after a non-BSR address it uses address = slot id.
    pub ep0_ready: bool,
    /// EP0 transfer ring owned by this slot.
    pub ep0: TrbRing,
}

impl SlotInfo {
    /// Placeholder for an unallocated slot (slot_id 0, empty EP0 ring).
    pub const fn empty() -> Self {
        Self {
            slot_id: 0,
            port: 0,
            speed: 0,
            ep0_ready: false,
            ep0: TrbRing::empty(),
        }
    }
}

/// Build the 4-dword input slot context.
///
/// `route_string` is zero for a device on a root hub port; `port_number` is
/// the 1-based root hub port number the controller looks up.
pub fn build_slot_context(route_string: u32, speed: u32, port_number: u8, state: u32) -> [u32; 4] {
    let mut ctx = [0u32; 4];
    // DWord 0: route string bits 19:0, device speed bits 23:20.
    ctx[0] = route_string & 0x000F_FFFF | (speed << 20);
    // DWord 1: root hub port number bits 23:16.
    ctx[1] = (port_number as u32) << 16;
    // DWord 2: interrupter target bits 31:22 = 0 (interrupter 0).
    ctx[2] = 0;
    // DWord 3: slot state bits 31:27. The controller overwrites this with
    // the state it actually reaches (DEFAULT for BSR, ADDRESSED otherwise).
    ctx[3] = state << 27;
    ctx
}

/// Build the 5-dword input EP0 context for a control endpoint.
///
/// The dequeue pointer is the ring base with the cycle (DCS) bit set, so the
/// controller starts consuming at the ring base with cycle state 1.
pub fn build_ep0_context(ring_phys: u64, max_packet: u32) -> [u32; 5] {
    let mut ctx = [0u32; 5];
    // DWord 0: EP state bits 2:0 (the controller forces RUNNING), interval
    // exponent bits 23:16 = 0, max primary streams bits 11:10 = 0.
    ctx[0] = EP_STATE_RUNNING;
    // DWord 1: max packet size bits 31:16, max burst bits 15:8 = 0,
    // endpoint type bits 5:3 = control.
    ctx[1] = (max_packet << 16) | (EP_TYPE_CONTROL << 3);
    // DWords 2-3: dequeue pointer = ring base | cycle bit.
    ctx[2] = ring_phys as u32 | 1;
    ctx[3] = (ring_phys >> 32) as u32;
    // DWord 4: average TRB length / max burst = 0.
    ctx[4] = 0;
    ctx
}

/// Build the 5-dword input context for an interrupt IN endpoint.
///
/// `interval_exp` is the endpoint context interval exponent (bits 23:16 of
/// DWord 0); QEMU and the xHCI spec compute the polling interval as
/// `2^interval_exp` microframes.
pub fn build_interrupt_in_context(
    ring_phys: u64,
    max_packet: u32,
    interval_exp: u8,
) -> [u32; 5] {
    let mut ctx = [0u32; 5];
    // DWord 0: running state and interval exponent.
    ctx[0] = EP_STATE_RUNNING | ((interval_exp as u32) << 16);
    // DWord 1: max packet size, max burst 0, endpoint type interrupt IN.
    ctx[1] = (max_packet << 16) | (EP_TYPE_INTERRUPT_IN << 3);
    // DWords 2-3: dequeue pointer = ring base | cycle state 1.
    ctx[2] = ring_phys as u32 | 1;
    ctx[3] = (ring_phys >> 32) as u32;
    // DWord 4: average TRB length (one packet per transfer).
    ctx[4] = max_packet;
    ctx
}

/// Build the input slot context for Configure Endpoint.
///
/// Only the Context Entries field is consumed by the controller during a
/// Configure Endpoint command; it must name the highest endpoint context
/// index present in the input context (slot = 0, EP0 = 1, EP1 OUT = 2,
/// EP1 IN = 3, ...).
pub fn build_configure_slot_context(
    port_number: u8,
    speed: u32,
    highest_dci: u8,
) -> [u32; 4] {
    let mut ctx = build_slot_context(0, speed, port_number, SLOT_STATE_ADDRESSED);
    ctx[0] |= ((highest_dci as u32) & 0x1F) << 27;
    ctx
}

/// Write an input context (control + slot + EP0) into a DMA buffer.
///
/// # Safety
/// `dst` must point at a writable DMA region of at least 96 bytes.
pub unsafe fn write_input_context(
    dst: *mut u8,
    slot_ctx: &[u32; 4],
    ep0_ctx: &[u32; 5],
) {
    // SAFETY: the caller guarantees `dst` spans 96 bytes of DMA memory;
    // writes stay at +0 (control), +32 (slot) and +64 (EP0).
    unsafe {
        let d32 = dst as *mut u32;
        *d32 = 0;
        *d32.add(1) = 3;
        for i in 0..4 {
            *d32.add(8 + i) = slot_ctx[i];
        }
        for i in 0..5 {
            *d32.add(16 + i) = ep0_ctx[i];
        }
    }
}

/// Write a Configure Endpoint input context into the shared 4 KiB DMA frame.
///
/// The Add Context flags request the slot context and endpoint `dci`; the
/// Drop Context flags stay zero. Endpoint contexts are 32 bytes each, with
/// the slot context at +32 and endpoint context `dci` at `+32 + 32*dci`.
///
/// # Safety
/// `dst` must point at a writable 4 KiB DMA frame (the controller-owned
/// shared input context frame).
pub unsafe fn write_configure_input_context(
    dst: *mut u8,
    slot_ctx: &[u32; 4],
    dci: u8,
    ep_ctx: &[u32; 5],
) {
    // SAFETY: the caller guarantees `dst` spans a 4 KiB DMA frame; clearing
    // it prevents stale contexts from an earlier Address Device command from
    // being consumed, and all writes stay inside the frame.
    unsafe {
        core::ptr::write_bytes(dst, 0, 4096);
        let d32 = dst as *mut u32;
        // Input control context: drop flags = 0, add slot + endpoint dci.
        *d32 = 0;
        *d32.add(1) = 1 | (1u32 << dci);
        for i in 0..4 {
            *d32.add(8 + i) = slot_ctx[i];
        }
        let ep_offset = 8 + 8 * dci as usize;
        for i in 0..5 {
            *d32.add(ep_offset + i) = ep_ctx[i];
        }
    }
}

/// Read the PORTSC of root hub port register `index`.
pub fn port_read(ctrl_op_base: u64, index: u8) -> u32 {
    regs::read32(ctrl_op_base, regs::portsc_offset(index))
}

/// Device Speed value of a PORTSC register.
pub const fn port_speed(portsc: u32) -> u32 {
    (portsc >> regs::PORTSC_SPEED_SHIFT) & 0xF
}

/// Reset one root hub port and acknowledge its change bits.
///
/// Writing PORTSC_PR starts the reset; the controller clears PR and sets PRC
/// when done. The change bits are then cleared with a separate write-1-to-
/// clear write that must not contain PR or WPR (either would retrigger a
/// reset). A 50 ms wait covers real hardware; QEMU completes synchronously.
pub fn port_reset(op_base: u64, index: u8) -> Result<(), &'static str> {
    let offset = regs::portsc_offset(index);
    let portsc = regs::read32(op_base, offset);
    if portsc & regs::PORTSC_CCS == 0 {
        return Err("xHCI: port has no device");
    }
    regs::write32(op_base, offset, regs::PORTSC_PR);
    crate::usb::uhci::usb_delay_ms(50);
    for _ in 0..1000 {
        let portsc = regs::read32(op_base, offset);
        if portsc & regs::PORTSC_PR == 0 {
            // Acknowledge every change bit the reset may have raised.
            let clear = regs::PORTSC_CSC
                | regs::PORTSC_PEC
                | regs::PORTSC_WRC
                | regs::PORTSC_OCC
                | regs::PORTSC_PRC
                | regs::PORTSC_PLC;
            regs::write32(op_base, offset, clear);
            return Ok(());
        }
        crate::arch::pause();
    }
    Err("xHCI: port reset timeout")
}

/// Submit a command TRB and ring the command doorbell.
///
/// Returns the TRB address the completion event will reference.
pub fn submit_command(
    db_base: u64,
    cmd_ring: &mut TrbRing,
    slot_id: u8,
    trb_type: u32,
    parameter: u64,
    extra_control: u32,
) -> u64 {
    let idx = cmd_ring.reserve();
    let control = ring::trb_control(trb_type, slot_id, 0) | extra_control;
    // SAFETY: `idx` comes from `reserve` and is below the Link TRB.
    unsafe {
        cmd_ring.write_trb(idx, parameter, 0, control);
    }
    let addr = cmd_ring.phys + ring::TRB_SIZE as u64 * idx as u64;
    ring::ring_command_doorbell(db_base, cmd_ring);
    addr
}

/// Enable Slot command payload: no parameter, slot id reported by the
/// completion event.
pub fn enable_slot_trb(db_base: u64, cmd_ring: &mut TrbRing) -> u64 {
    submit_command(db_base, cmd_ring, 0, ring::TRB_ENABLE_SLOT, 0, 0)
}

/// Address Device command payload.
///
/// `bsr` blocks the controller-side SET_ADDRESS (device stays at address 0,
/// slot state DEFAULT); without it the controller assigns USB address
/// `slot_id` and moves the slot to ADDRESSED.
pub fn address_device_trb(
    db_base: u64,
    cmd_ring: &mut TrbRing,
    slot_id: u8,
    input_ctx_phys: u64,
    bsr: bool,
) -> u64 {
    let mut control = 0;
    if bsr {
        control |= 1 << 9; // TRB_CR_BSR
    }
    submit_command(db_base, cmd_ring, slot_id, ring::TRB_ADDRESS_DEVICE, input_ctx_phys, control)
}

/// Configure Endpoint command payload: add the endpoint context named by
/// `dci` from the input context at `input_ctx_phys`.
pub fn configure_endpoint_trb(
    db_base: u64,
    cmd_ring: &mut TrbRing,
    slot_id: u8,
    input_ctx_phys: u64,
) -> u64 {
    submit_command(
        db_base,
        cmd_ring,
        slot_id,
        ring::TRB_CONFIGURE_ENDPOINT,
        input_ctx_phys,
        0,
    )
}