// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! EP0 control transfers over xHCI.
//!
//! A control transfer is a TRB chain on the slot's EP0 ring: SETUP (immediate
//! 8-byte packet, chained) -> optional DATA (chained, direction from
//! bmRequestType bit 7) -> STATUS (interrupt-on-completion, terminates the
//! chain). The chain is kicked with the slot doorbell (endpoint id 1) and
//! confirmed by the transfer event whose TRB pointer is the STATUS TRB
//! address.
//!
//! The DATA stage uses one DMA frame as its buffer, so transfers are capped
//! at 4 KiB, the same limit as the UHCI path.

use super::ring::{self, TrbRing};
use super::XhciController;
use crate::memory::frame::{alloc_frame_below, free_frame, phys_to_virt};
use crate::usb::uhci::USB_DMA_LIMIT;

/// Maximum bytes in one control transfer data stage (one DMA frame).
pub const MAX_CONTROL_DATA: usize = 4096;

/// Bounded wait for the completion event; QEMU completes emulated-device
/// transfers synchronously, so this only expires on a real fault.
const MAX_POLL_ITERATIONS: u64 = 2_000_000;

/// Encode the 8-byte USB setup packet as the little-endian value stored in
/// the SETUP TRB parameter field.
fn setup_packet_u64(
    bm_request_type: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    w_length: u16,
) -> u64 {
    (bm_request_type as u64)
        | ((b_request as u64) << 8)
        | ((w_value as u64) << 16)
        | ((w_index as u64) << 32)
        | ((w_length as u64) << 48)
}

/// Allocate one zeroed DMA frame for the data stage, or None without data.
fn alloc_data_buffer(data_len: usize) -> Result<Option<u64>, &'static str> {
    if data_len == 0 {
        return Ok(None);
    }
    if data_len > MAX_CONTROL_DATA {
        return Err("xHCI: control transfer data stage too large");
    }
    alloc_frame_below(USB_DMA_LIMIT)
        .map(Some)
        .ok_or("xHCI: out of memory for control transfer buffer")
}

/// Run one EP0 control transfer against an addressed slot.
///
/// `slot_id` is the xHCI slot id; the logical USB address used by the
/// enumeration layer is `0x80 | slot_id`. Blocks until the transfer event
/// arrives or the bounded wait expires.
pub fn xhci_control_transfer(
    ctrl: &mut XhciController,
    slot_id: u8,
    bm_request_type: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    data: &mut [u8],
) -> Result<(), &'static str> {
    match ctrl.slot(slot_id) {
        Some(slot) if slot.ep0_ready => {}
        Some(_) => return Err("xHCI: slot EP0 is not ready"),
        None => return Err("xHCI: no such slot"),
    }

    let is_in = bm_request_type & 0x80 != 0;
    let data_len = data.len();
    let data_phys = alloc_data_buffer(data_len)?;

    // Copy the OUT payload into the DMA buffer before kicking the ring.
    if let Some(phys) = data_phys {
        if !is_in && data_len > 0 {
            // SAFETY: `phys` is a freshly allocated zeroed frame and the
            // direct map is active; the copy stays within one page.
            unsafe {
                let dst = phys_to_virt(phys) as *mut u8;
                for i in 0..data_len {
                    dst.add(i).write(data[i]);
                }
            }
        }
    }

    // Build the TRB chain on the slot's EP0 ring and kick it. The ring borrow
    // ends before the event ring is polled; `db_base` is copied out first so
    // it does not conflict with the ring borrow.
    let db_base = ctrl.db_base;
    let status_addr = {
        let ring = ctrl.ep0_ring(slot_id).ok_or("xHCI: missing EP0 ring")?;
        let setup = setup_packet_u64(bm_request_type, b_request, w_value, w_index, data_len as u16);
        let addr = build_chain(ring, slot_id, setup, data_phys, data_len, is_in);
        ring::ring_slot_doorbell(db_base, slot_id, 1, ring);
        addr
    };

    let result = wait_transfer_event(ctrl, db_base, status_addr, slot_id);

    // Copy the IN payload back to the caller.
    if result.is_ok() && is_in {
        if let Some(phys) = data_phys {
            if data_len > 0 {
                // SAFETY: the completion event proves the controller finished
                // DMA; the buffer is no longer owned by the device and the
                // copy stays within one page.
                unsafe {
                    let src = phys_to_virt(phys) as *const u8;
                    for i in 0..data_len {
                        data[i] = src.add(i).read();
                    }
                }
            }
        }
    }

    // Return the data frame only after a confirmed completion; on failure the
    // controller may still own it, so it is intentionally leaked.
    if result.is_ok() {
        if let Some(phys) = data_phys {
            // SAFETY: the completion event proves the controller finished DMA
            // into this frame and unmapped it; nothing references it now.
            unsafe {
                let _ = free_frame(phys);
            }
        }
    }

    result
}

/// Write the SETUP[/DATA]/STATUS chain into `ring` and return the physical
/// address of the STATUS TRB (the pointer the completion event references).
fn build_chain(
    ring: &mut TrbRing,
    slot_id: u8,
    setup: u64,
    data_phys: Option<u64>,
    data_len: usize,
    is_in: bool,
) -> u64 {
    // SETUP TRB: immediate data, chained to the next TRB.
    let setup_idx = ring.reserve();
    // SAFETY: `setup_idx` comes from `reserve` and is below the Link TRB.
    unsafe {
        ring.write_trb(
            setup_idx,
            setup,
            8,
            ring::trb_control(ring::TRB_SETUP, slot_id, 0) | ring::TRB_IDT | ring::TRB_CHAIN,
        );
    }

    if let Some(phys) = data_phys {
        // DATA TRB: buffer address in the parameter field, length in the
        // status field, direction bit mirrors bmRequestType bit 7.
        let mut control = ring::trb_control(ring::TRB_DATA, slot_id, 0) | ring::TRB_CHAIN;
        if is_in {
            control |= ring::TRB_DIR_IN;
        }
        let data_idx = ring.reserve();
        // SAFETY: `data_idx` comes from `reserve` and is below the Link TRB.
        unsafe {
            ring.write_trb(data_idx, phys, data_len as u32, control);
        }
    }

    // STATUS TRB: interrupt on completion, terminates the chain. Its length
    // field is reported back in the completion event.
    let status_idx = ring.reserve();
    // SAFETY: `status_idx` comes from `reserve` and is below the Link TRB.
    unsafe {
        ring.write_trb(
            status_idx,
            0,
            data_len as u32,
            ring::trb_control(ring::TRB_STATUS, slot_id, 0) | ring::TRB_IOC,
        );
    }
    ring.phys + ring::TRB_SIZE as u64 * status_idx as u64
}

/// Poll the event ring until the transfer event for `status_addr` arrives.
fn wait_transfer_event(
    ctrl: &mut XhciController,
    db_base: u64,
    status_addr: u64,
    slot: u8,
) -> Result<(), &'static str> {
    for _ in 0..MAX_POLL_ITERATIONS {
        if let Some(entry) = ctrl.poll_event() {
            if entry.ev_type == ring::EVENT_TRANSFER {
                if entry.ptr == status_addr && entry.slot == slot {
                    if entry.ccode == ring::CC_SUCCESS || entry.ccode == ring::CC_SHORT_PACKET {
                        return Ok(());
                    }
                    return Err("xHCI: control transfer failed");
                }
                // A transfer event for an interrupt endpoint or another slot:
                // not ours, hand it to the HID path and keep polling.
                super::interrupt::handle_transfer_event(db_base, entry);
                continue;
            }
            // Port status and host controller events carry no completion.
            continue;
        }
        crate::arch::pause();
    }
    Err("xHCI: control transfer timeout")
}