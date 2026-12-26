// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! xHCI interrupt IN endpoints for HID devices.
//!
//! Each HID interrupt IN endpoint gets its own transfer ring and DMA data
//! frame. The endpoint is added with Configure Endpoint, armed with one
//! Normal TRB (interrupt on completion), and re-armed after every completion.
//! QEMU NAKs the transfer until the HID device has a report, then wakes the
//! endpoint and posts a Transfer Event; [`xhci_interrupt_poll`] drains those
//! events from the shared event ring and dispatches the report to
//! `hid_process_input`.

use super::regs;
use super::ring::{self, TrbRing};
use super::slot::{
    build_configure_slot_context, build_interrupt_in_context, configure_endpoint_trb,
    write_configure_input_context,
};
use super::{is_xhci_address, xhci_controller, xhci_slot_from_address, XhciController};
use crate::memory::frame::{alloc_frame_below, phys_to_virt};
use crate::usb::hid::{hid_process_input, HID_DEVICES, HID_MAX_DEVICES};
use crate::usb::uhci::USB_DMA_LIMIT;

/// Maximum tracked xHCI HID interrupt endpoints (matches `HID_DEVICES`).
const MAX_INTERRUPTS: usize = 4;
/// Largest interrupt report copied from the DMA frame per completion.
const MAX_REPORT: usize = 255;
/// Bound on event-ring entries drained in one poll call.
const MAX_EVENTS_PER_POLL: usize = 32;

/// One configured xHCI interrupt IN endpoint.
struct XhciInterrupt {
    slot_id: u8,
    dci: u8,
    hid_index: usize,
    ring: TrbRing,
    data_phys: u64,
    max_packet: u16,
    /// Physical address of the Normal TRB currently owned by the controller.
    armed_trb: u64,
}

/// Interrupt endpoint table (one slot per HID interface).
static mut XHCI_INTERRUPTS: [Option<XhciInterrupt>; MAX_INTERRUPTS] =
    [None, None, None, None];

/// Convert a HID endpoint interval into the xHCI endpoint context exponent.
///
/// High/SuperSpeed encode the interval directly as `2^(bInterval-1)`
/// microframes. Full/LowSpeed bInterval is in 1 ms frames, so the interval is
/// rounded up to the next power-of-two microframe count.
fn interval_exponent(speed: u32, interval: u8) -> u8 {
    let b = interval.max(1) as u32;
    if speed == regs::PORT_SPEED_HIGH || speed == regs::PORT_SPEED_SUPER {
        return b.saturating_sub(1).min(15) as u8;
    }
    let microframes = b.saturating_mul(8);
    let mut exp = 0u32;
    while exp < 15 && (1u32 << exp) < microframes {
        exp += 1;
    }
    exp as u8
}

/// Allocate a zeroed DMA frame below the controller's 4 GiB limit.
fn alloc_dma_frame(what: &'static str) -> Result<u64, &'static str> {
    alloc_frame_below(USB_DMA_LIMIT).ok_or(what)
}

/// Configure an interrupt IN endpoint, arm its first transfer and register
/// the HID device index that receives completed reports.
pub fn xhci_interrupt_init(
    ctrl: &mut XhciController,
    device_address: u8,
    endpoint_address: u8,
    max_packet: u16,
    interval: u8,
    hid_index: usize,
) -> Result<usize, &'static str> {
    if !is_xhci_address(device_address) {
        return Err("xHCI HID: device address is not an xHCI address");
    }
    let slot_id = xhci_slot_from_address(device_address);
    if slot_id == 0 {
        return Err("xHCI HID: invalid slot id");
    }
    let endpoint_number = endpoint_address & 0x0F;
    if endpoint_address & 0x80 == 0 || endpoint_number == 0 {
        return Err("xHCI HID: endpoint is not an IN endpoint");
    }
    if max_packet == 0 || max_packet as usize > MAX_REPORT {
        return Err("xHCI HID: invalid interrupt packet size");
    }
    let dci = endpoint_number as u16 * 2 + 1;
    if dci > 31 {
        return Err("xHCI HID: endpoint id out of range");
    }
    let dci = dci as u8;

    // Find a free table entry without holding the borrow across setup.
    let mut free_index = None;
    // SAFETY: single-CPU boot path; entries are only inspected for None.
    unsafe {
        for i in 0..XHCI_INTERRUPTS.len() {
            if XHCI_INTERRUPTS[i].is_none() {
                free_index = Some(i);
                break;
            }
        }
    }
    let table_index = free_index.ok_or("xHCI HID: too many interrupt endpoints")?;

    let (port, speed) = {
        let slot = ctrl.slot(slot_id).ok_or("xHCI HID: slot not found")?;
        (slot.port + 1, slot.speed)
    };
    let db_base = ctrl.db_base;
    let ictx_virt = ctrl.ictx_virt;
    let ictx_phys = ctrl.ictx_phys;
    let exp = interval_exponent(speed, interval);

    let ring_phys = alloc_dma_frame("xHCI HID: out of memory for interrupt ring")?;
    let data_phys = match alloc_dma_frame("xHCI HID: out of memory for interrupt buffer") {
        Ok(phys) => phys,
        Err(error) => {
            // SAFETY: the ring frame was allocated above and is not published.
            unsafe {
                let _ = crate::memory::frame::free_frame(ring_phys);
            }
            return Err(error);
        }
    };
    let ring_virt = phys_to_virt(ring_phys) as *mut ring::Trb;
    let mut ring = TrbRing::new(ring_phys, ring_virt, ring::EP_RING_TRBS);
    let slot_ctx = build_configure_slot_context(port, speed, dci);
    let ep_ctx = build_interrupt_in_context(ring_phys, max_packet as u32, exp);

    // SAFETY: `ictx_virt` is the controller's dedicated 4 KiB input
    // context frame; the builder only writes inside that frame.
    unsafe {
        write_configure_input_context(ictx_virt, &slot_ctx, dci, &ep_ctx);
    }

    configure_endpoint_trb(db_base, &mut ctrl.cmd, slot_id, ictx_phys);
    let event = match ctrl.wait_command() {
        Ok(event) => event,
        Err(error) => {
            // SAFETY: setup failed before the ring or buffer were exposed to
            // the controller; reclaim both frames.
            unsafe {
                let _ = crate::memory::frame::free_frame(ring_phys);
                let _ = crate::memory::frame::free_frame(data_phys);
            }
            return Err(error);
        }
    };
    if event.ccode != ring::CC_SUCCESS {
        crate::kprintln!(
            "[xHCI HID] Configure Endpoint failed: ccode={} slot={}",
            event.ccode,
            event.slot
        );
        // SAFETY: the command failed, so the endpoint never used this ring
        // or buffer; reclaim the frames.
        unsafe {
            let _ = crate::memory::frame::free_frame(ring_phys);
            let _ = crate::memory::frame::free_frame(data_phys);
        }
        return Err("xHCI HID: configure endpoint failed");
    }

    let idx = ring.reserve();
    let control = ring::trb_control(ring::TRB_NORMAL, slot_id, 0) | ring::TRB_IOC;
    // SAFETY: `idx` comes from `reserve` and is below the Link TRB.
    unsafe {
        ring.write_trb(idx, data_phys, max_packet as u32, control);
    }
    let armed_trb = ring.phys + ring::TRB_SIZE as u64 * idx as u64;
    ring::ring_slot_doorbell(db_base, slot_id, dci as u32, &mut ring);

    let endpoint = XhciInterrupt {
        slot_id,
        dci,
        hid_index,
        ring,
        data_phys,
        max_packet,
        armed_trb,
    };
    // SAFETY: single-CPU boot path; the free slot was found above and is
    // written once before polling starts.
    unsafe {
        XHCI_INTERRUPTS[table_index] = Some(endpoint);
    }
    crate::kprintln!(
        "[xHCI HID] Interrupt IN ready: slot={} ep={:#04x} dci={} max_packet={} interval_exp={}",
        slot_id,
        endpoint_address,
        dci,
        max_packet,
        exp
    );
    Ok(table_index)
}

/// Configure every HID interrupt IN endpoint discovered for `device_address`
/// on the xHCI controller. Called after `parse_configuration_descriptor`
/// registered the HID interfaces and while enumeration still owns the
/// controller, so the Configure Endpoint command can use the existing borrow.
pub fn xhci_configure_hid_endpoints(
    ctrl: &mut XhciController,
    device_address: u8,
) -> Result<(), &'static str> {
    if !is_xhci_address(device_address) {
        return Ok(());
    }
    for hid_index in 0..HID_MAX_DEVICES {
        // SAFETY: single-CPU boot path; copy the descriptor fields and drop
        // the borrow before issuing the Configure Endpoint command.
        let pending = unsafe {
            match HID_DEVICES[hid_index].as_ref() {
                Some(device)
                    if device.address == device_address && device.interrupt_index.is_none() =>
                {
                    Some((
                        device.endpoint_address,
                        device.max_packet_size,
                        device.interval,
                    ))
                }
                _ => None,
            }
        };
        let Some((endpoint_address, max_packet, interval)) = pending else {
            continue;
        };
        let table_index = xhci_interrupt_init(
            ctrl,
            device_address,
            endpoint_address,
            max_packet,
            interval,
            hid_index,
        )?;
        // SAFETY: single-CPU boot path; record the endpoint table index on the
        // same HID device entry that was read above.
        unsafe {
            if let Some(device) = HID_DEVICES[hid_index].as_mut() {
                device.interrupt_index = Some(table_index);
            }
        }
    }
    Ok(())
}

/// True when a HID report carries a non-release event (key or button move).
fn report_has_activity(data: &[u8]) -> bool {
    if data.len() >= 8 {
        let keyboard = data[0] != 0 || data[2..8].iter().any(|&key| key != 0);
        if keyboard {
            return true;
        }
    }
    data.len() >= 3 && (data[0] != 0 || data[1] != 0 || data[2] != 0)
}

/// Re-arm the interrupt ring with a fresh Normal TRB and ring its doorbell.
fn rearm(ctrl_db: u64, index: usize) {
    // SAFETY: single-CPU polling; the entry at `index` remains published for
    // the lifetime of the controller and is only mutated here.
    let Some(endpoint) = (unsafe { XHCI_INTERRUPTS[index].as_mut() }) else {
        return;
    };
    let idx = endpoint.ring.reserve();
    let control =
        ring::trb_control(ring::TRB_NORMAL, endpoint.slot_id, 0) | ring::TRB_IOC;
    // SAFETY: `idx` comes from `reserve` and is below the Link TRB.
    unsafe {
        endpoint
            .ring
            .write_trb(idx, endpoint.data_phys, endpoint.max_packet as u32, control);
    }
    endpoint.armed_trb = endpoint.ring.phys + ring::TRB_SIZE as u64 * idx as u64;
    ring::ring_slot_doorbell(ctrl_db, endpoint.slot_id, endpoint.dci as u32, &mut endpoint.ring);
}

/// Handle one Transfer Event from the shared event ring.
pub(super) fn handle_transfer_event(ctrl_db: u64, entry: ring::EvEntry) {
    if entry.ccode != ring::CC_SUCCESS && entry.ccode != ring::CC_SHORT_PACKET {
        crate::kprintln!(
            "[xHCI HID] Transfer error: slot={} dci={} ccode={}",
            entry.slot,
            entry.epid,
            entry.ccode
        );
        return;
    }

    let mut found = None;
    // SAFETY: single-CPU polling; locate the matching endpoint without
    // holding a borrow while copying or dispatching the report.
    unsafe {
        for i in 0..XHCI_INTERRUPTS.len() {
            if let Some(endpoint) = XHCI_INTERRUPTS[i].as_ref() {
                if endpoint.slot_id == entry.slot
                    && endpoint.dci == entry.epid
                    && endpoint.armed_trb == entry.ptr
                {
                    found = Some(i);
                    break;
                }
            }
        }
    }
    let Some(index) = found else {
        return;
    };

    let (hid_index, max_packet) = {
        // SAFETY: entry was found in the table above and is not removed.
        let Some(endpoint) = (unsafe { XHCI_INTERRUPTS[index].as_ref() }) else {
            return;
        };
        (endpoint.hid_index, endpoint.max_packet as u32)
    };
    let consumed = if entry.residual >= max_packet {
        0
    } else {
        (max_packet - entry.residual) as usize
    };

    let mut data = [0u8; MAX_REPORT];
    if consumed > 0 {
        // SAFETY: the completion event proves the controller finished DMA
        // into this endpoint's persistent frame; `consumed` is bounded by
        // `max_packet <= MAX_REPORT`.
        unsafe {
            let Some(endpoint) = XHCI_INTERRUPTS[index].as_ref() else {
                return;
            };
            let src = phys_to_virt(endpoint.data_phys) as *const u8;
            for (i, byte) in data.iter_mut().take(consumed).enumerate() {
                *byte = src.add(i).read();
            }
        }
    }

    rearm(ctrl_db, index);
    if consumed > 0 {
        hid_process_input(hid_index, &data[..consumed]);
        if report_has_activity(&data[..consumed]) {
            crate::kprintln!("XHCI_HID_INPUT_OK len={}", consumed);
        }
    }
}

/// Drain xHCI event-ring Transfer Events and deliver HID interrupt reports.
///
/// Called from `usb_poll()` on syscall dispatch and while the stdin read loop
/// is waiting for COM2 input. Events for other endpoints/slots are ignored
/// after the controller has advanced its event-ring consumer pointer.
pub fn xhci_interrupt_poll() {
    let Some(ctrl) = xhci_controller() else {
        return;
    };
    let db_base = ctrl.db_base;
    for _ in 0..MAX_EVENTS_PER_POLL {
        let Some(entry) = ctrl.poll_event() else {
            break;
        };
        if entry.ev_type == ring::EVENT_TRANSFER {
            handle_transfer_event(db_base, entry);
        }
    }
}
