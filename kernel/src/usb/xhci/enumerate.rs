// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! xHCI port enumeration.
//!
//! For every root hub port with a connected device this runs the full xHCI
//! bring-up sequence: port reset, Enable Slot, Address Device with BSR (the
//! device stays at USB address 0 so the descriptor can be read), the first
//! 8-byte descriptor read to learn bMaxPacketSize0, Address Device without
//! BSR (the controller assigns USB address = slot id), then the device and
//! configuration descriptors and SET_CONFIGURATION over EP0.
//!
//! The logical USB address handed to the rest of the stack is `0x80 | slot`,
//! which keeps xHCI devices out of the UHCI address space (1..=N).

use super::control::xhci_control_transfer;
use super::regs;
use super::ring;
use super::slot::{
    address_device_trb, build_ep0_context, build_slot_context, enable_slot_trb, port_read,
    port_reset, port_speed, write_input_context, MAX_TRACKED_SLOTS, SLOT_STATE_ADDRESSED,
    SLOT_STATE_DEFAULT,
};
use super::XhciController;
use crate::usb::usb_descriptor::{parse_configuration_descriptor, parse_device_descriptor};
use crate::usb::usb_device::usb_register_device;

// USB request types and standard requests used during enumeration.
const REQ_DEVICE_TO_HOST: u8 = 0x80;
const REQ_HOST_TO_DEVICE: u8 = 0x00;
const REQ_GET_DESCRIPTOR: u8 = 0x06;
const REQ_SET_CONFIGURATION: u8 = 0x09;
const DESC_DEVICE: u16 = 0x01;
const DESC_CONFIGURATION: u16 = 0x02;

/// Enumerate every device attached to the xHCI root hub.
///
/// Prints `XHCI_OK` when at least one device completed enumeration and
/// `XHCI_FAIL` when a connected port could not be brought up.
pub fn xhci_enumerate_ports() {
    let ctrl = match super::xhci_controller() {
        Some(ctrl) => ctrl,
        None => return,
    };

    let mut enumerated = 0usize;
    let mut failed = false;
    for port_index in 0..ctrl.max_ports {
        let portsc = port_read(ctrl.op_base, port_index);
        if portsc & regs::PORTSC_CCS == 0 {
            continue;
        }
        crate::kprintln!(
            "[xHCI] Device on root hub port {}, speed={}",
            port_index + 1,
            port_speed(portsc)
        );
        match enumerate_xhci_device(ctrl, port_index) {
            Ok(()) => enumerated += 1,
            Err(error) => {
                crate::kprintln!("[xHCI] Port {} enumeration failed: {}", port_index + 1, error);
                failed = true;
            }
        }
    }

    if enumerated > 0 {
        crate::kprintln!("XHCI_OK");
    }
    if failed {
        crate::kprintln!("XHCI_FAIL");
    }
}

/// Bring up one device on root hub port register `port_index` (0-based).
fn enumerate_xhci_device(ctrl: &mut XhciController, port_index: u8) -> Result<(), &'static str> {
    let port_number = port_index + 1;

    // 1. Reset the port so the device leaves the reset state.
    port_reset(ctrl.op_base, port_index)?;
    let speed = port_speed(port_read(ctrl.op_base, port_index));

    // 2. Enable Slot; the completion event carries the assigned slot id.
    enable_slot_trb(ctrl.db_base, &mut ctrl.cmd);
    let event = ctrl.wait_command()?;
    if event.ccode != ring::CC_SUCCESS {
        return Err("xHCI: enable slot failed");
    }
    let slot_id = event.slot;
    if slot_id == 0 || slot_id as usize >= MAX_TRACKED_SLOTS {
        return Err("xHCI: slot id out of tracked range");
    }
    ctrl.init_slot(slot_id, port_index, speed)?;

    // 3. Address Device with BSR: the device stays at USB address 0 and the
    //    slot moves to DEFAULT, so EP0 control transfers already work.
    address_device(ctrl, slot_id, port_number, speed, 64, true)?;

    // 4. Read the first 8 device-descriptor bytes to learn bMaxPacketSize0.
    let mut head = [0u8; 8];
    xhci_control_transfer(
        ctrl,
        slot_id,
        REQ_DEVICE_TO_HOST,
        REQ_GET_DESCRIPTOR,
        (DESC_DEVICE << 8) | 0,
        0,
        &mut head,
    )?;
    let max_packet = normalize_max_packet(head[7]);

    // 5. Address Device without BSR: the controller sends SET_ADDRESS(slot)
    //    and the slot moves to ADDRESSED.
    address_device(ctrl, slot_id, port_number, speed, max_packet, false)?;

    // 6. Full device descriptor.
    let mut descriptor = [0u8; 18];
    xhci_control_transfer(
        ctrl,
        slot_id,
        REQ_DEVICE_TO_HOST,
        REQ_GET_DESCRIPTOR,
        (DESC_DEVICE << 8) | 0,
        0,
        &mut descriptor,
    )?;
    let device = parse_device_descriptor(&descriptor)?;
    crate::kprintln!(
        "[xHCI] Slot {}: vendor={:#06x} product={:#06x} class={:#04x}",
        slot_id, device.id_vendor, device.id_product, device.b_device_class
    );

    // 7. Configuration descriptor: header first to learn the total length.
    let mut header = [0u8; 9];
    xhci_control_transfer(
        ctrl,
        slot_id,
        REQ_DEVICE_TO_HOST,
        REQ_GET_DESCRIPTOR,
        (DESC_CONFIGURATION << 8) | 0,
        0,
        &mut header,
    )?;
    let config_len = u16::from_le_bytes([header[2], header[3]]) as usize;
    if config_len > super::control::MAX_CONTROL_DATA {
        return Err("xHCI: configuration descriptor too large");
    }

    // 8. Full configuration descriptor.
    let mut config = alloc::vec![0u8; config_len];
    xhci_control_transfer(
        ctrl,
        slot_id,
        REQ_DEVICE_TO_HOST,
        REQ_GET_DESCRIPTOR,
        (DESC_CONFIGURATION << 8) | 0,
        0,
        &mut config,
    )?;

    // 9. Select the configuration, then parse interfaces (HID registration).
    let config_value = config[5];
    let mut no_data = [0u8; 0];
    xhci_control_transfer(
        ctrl,
        slot_id,
        REQ_HOST_TO_DEVICE,
        REQ_SET_CONFIGURATION,
        config_value as u16,
        0,
        &mut no_data,
    )?;
    let logical_address = 0x80 | slot_id;
    parse_configuration_descriptor(&config, port_index, logical_address)?;

    // 10. Add the HID interrupt IN endpoints to the slot (Configure Endpoint)
    //     and arm their first transfer before polling starts.
    super::interrupt::xhci_configure_hid_endpoints(ctrl, logical_address)?;

    // 11. Publish the device for the rest of the USB stack.
    usb_register_device(port_index, logical_address, device);
    Ok(())
}

/// Build the input context, submit Address Device and wait for completion.
///
/// After a successful command the EP0 ring state is reset to match the ring
/// the controller re-initialised from the input EP0 context.
fn address_device(
    ctrl: &mut XhciController,
    slot_id: u8,
    port_number: u8,
    speed: u32,
    max_packet: u32,
    bsr: bool,
) -> Result<(), &'static str> {
    let state = if bsr { SLOT_STATE_DEFAULT } else { SLOT_STATE_ADDRESSED };
    let slot_ctx = build_slot_context(0, speed, port_number, state);
    let ring_phys = ctrl
        .ep0_ring(slot_id)
        .map(|ring| ring.phys)
        .ok_or("xHCI: missing EP0 ring")?;
    let ep0_ctx = build_ep0_context(ring_phys, max_packet);

    // SAFETY: `ictx_virt` points at a dedicated 4 KiB DMA frame; the input
    // context occupies at most 96 bytes of it.
    unsafe {
        write_input_context(ctrl.ictx_virt, &slot_ctx, &ep0_ctx);
    }

    address_device_trb(ctrl.db_base, &mut ctrl.cmd, slot_id, ctrl.ictx_phys, bsr);
    let event = ctrl.wait_command()?;
    if event.ccode != ring::CC_SUCCESS {
        return Err("xHCI: address device failed");
    }
    // The controller re-initialised the EP0 ring from the input context; reset
    // the producer state to match, and mark EP0 usable for control transfers
    // (after a BSR address the device is still at USB address 0).
    ctrl.reset_ep0_ring(slot_id);
    ctrl.mark_ep0_ready(slot_id);
    Ok(())
}

/// Clamp a descriptor bMaxPacketSize0 to a valid power of two in 8..=64.
fn normalize_max_packet(value: u8) -> u32 {
    match value {
        8 | 16 | 32 | 64 => value as u32,
        _ => 64,
    }
}