//! UHCI interrupt transfer support.
//!
//! Implements USB interrupt IN polling for HID devices (keyboard/mouse).
//! Interrupt transfers are scheduled in the UHCI periodic schedule (frame list).
//! Each HID device gets a QH + qTD pair linked into a frame list slot.
//! The HC polls the interrupt endpoint when it reaches that frame slot.
//! `uhci_interrupt_poll()` checks qTD completion and dispatches received
//! data to `hid_process_input()`.

use crate::memory::frame::{alloc_frame, phys_to_virt};
use crate::usb::hid::{hid_process_input, HID_DEVICES};
use crate::usb::uhci::{
    FRAME_LIST_SIZE, UhciController, uhci_controller,
};
use crate::usb::uhci_transfer::{
    buffer_page_ptr, frame_list_entry, qh_link_ptr, Qh, Qtd, DESC_SIZE,
    QTD_TOKEN_ACTIVE, QTD_TOKEN_BABBLE, QTD_TOKEN_DATA_TOGGLE,
    QTD_TOKEN_HALTED, QTD_TOKEN_PID_IN, QTD_TOKEN_STALL,
};
use core::ptr::{read_volatile, write_volatile};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Max packet size for interrupt IN endpoint (keyboard/mouse).
const INTERRUPT_MAX_PACKET: usize = 8;

// ---------------------------------------------------------------------------
// Structures
// ---------------------------------------------------------------------------

/// One interrupt transfer (IN endpoint polling) for a HID device.
struct InterruptTransfer {
    /// Physical address of QH.
    qh_phys: u64,
    /// Virtual pointer to QH.
    qh_virt: *mut Qh,
    /// Physical address of qTD.
    qtd_phys: u64,
    /// Virtual pointer to qTD.
    qtd_virt: *mut Qtd,
    /// Physical address of data buffer.
    data_phys: u64,
    /// Virtual pointer to data buffer.
    data_virt: *mut u8,
    /// Frame list slot where QH is linked.
    slot: usize,
    /// USB device address.
    device_address: u8,
    /// Endpoint address (with direction bit, e.g. 0x81).
    endpoint_address: u8,
    /// Max packet size.
    max_packet_size: u8,
    /// Current data toggle (false=DATA0, true=DATA1).
    data_toggle: bool,
    /// Whether this transfer is active (submitted to HC).
    active: bool,
}

/// Global interrupt transfer table (one slot per HID device).
static mut INTERRUPT_TRANSFERS: [Option<InterruptTransfer>; 4] =
    [None, None, None, None];

// ---------------------------------------------------------------------------
// Descriptor builders
// ---------------------------------------------------------------------------

/// Build an interrupt IN qTD.
fn build_interrupt_qtd(transfer: &InterruptTransfer) {
    let toggle = if transfer.data_toggle {
        QTD_TOKEN_DATA_TOGGLE
    } else {
        0
    };
    let qtd = Qtd {
        next_ptr: qh_link_ptr(transfer.qtd_phys, true), // self-terminating
        alt_next_ptr: qh_link_ptr(0, true),
        token: QTD_TOKEN_ACTIVE
            | toggle
            | QTD_TOKEN_PID_IN
            | (INTERRUPT_MAX_PACKET as u32 & 0x0FFF),
        buffer_page_0: buffer_page_ptr(transfer.data_phys, 0),
        buffer_page_1: 0,
        buffer_page_2: 0,
        buffer_page_3: 0,
        buffer_page_4: 0,
    };
    unsafe { write_volatile(transfer.qtd_virt, qtd); }
}

/// Build the interrupt QH linking to the qTD.
fn build_interrupt_qh(transfer: &InterruptTransfer) {
    let qh = Qh {
        link_ptr: qh_link_ptr(0, true),   // self-terminating QH link
        element_ptr: qh_link_ptr(transfer.qtd_phys, false),
        token: 0,
        buffer_page_0: 0,
        buffer_page_1: 0,
        buffer_page_2: 0,
        buffer_page_3: 0,
        buffer_page_4: 0,
    };
    unsafe { write_volatile(transfer.qh_virt, qh); }
}

/// Link QH into a frame list slot.
fn link_qh_to_frame_list(
    ctrl: &UhciController,
    slot: usize,
    qh_phys: u64,
) -> Result<(), &'static str> {
    if slot >= FRAME_LIST_SIZE {
        return Err("USB: frame list slot out of range");
    }
    let entry = frame_list_entry(qh_phys, false);
    let virt = ctrl.frame_list_virt();
    unsafe {
        write_volatile(virt.add(slot), entry);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Initialize an interrupt IN transfer for a HID device.
///
/// Allocates DMA memory (QH + qTD in one frame, data buffer in another),
/// builds the descriptor chain, and links the QH into the frame list.
///
/// Returns the index into `INTERRUPT_TRANSFERS` (used by `hid_process_input`).
pub fn uhci_interrupt_init(
    device_address: u8,
    endpoint_address: u8,
    max_packet_size: u8,
    interval: u8,
) -> Result<usize, &'static str> {
    let ctrl = match uhci_controller() {
        Some(c) => c,
        None => return Err("no UHCI controller"),
    };

    // Find a free slot in interrupt transfers.
    let mut free_index: Option<usize> = None;
    unsafe {
        for i in 0..INTERRUPT_TRANSFERS.len() {
            if INTERRUPT_TRANSFERS[i].is_none() {
                free_index = Some(i);
                break;
            }
        }
    }
    let index = free_index.ok_or("USB: too many interrupt transfers")?;

    // Allocate DMA memory: QH + qTD in one 4 KiB frame.
    let desc_phys = alloc_frame().ok_or("USB: out of memory for interrupt descriptor")?;
    let desc_virt = phys_to_virt(desc_phys) as *mut u8;
    unsafe {
        core::ptr::write_bytes(desc_virt, 0, DESC_SIZE * 2);
    }

    // Data buffer: one page is enough for interrupt IN (max 8 bytes).
    let data_phys = alloc_frame().ok_or("USB: out of memory for interrupt data")?;
    let data_virt = phys_to_virt(data_phys) as *mut u8;

    let qh_phys = desc_phys;
    let qh_virt = desc_virt as *mut Qh;
    let qtd_phys = desc_phys + DESC_SIZE as u64;
    let qtd_virt = unsafe { desc_virt.add(DESC_SIZE) as *mut Qtd };

    // Frame list slot based on device index (simplified periodicity).
    let slot = (index + 1) % FRAME_LIST_SIZE;

    // Build QH and qTD.
    let mut transfer = InterruptTransfer {
        qh_phys,
        qh_virt,
        qtd_phys,
        qtd_virt,
        data_phys,
        data_virt,
        slot,
        device_address,
        endpoint_address,
        max_packet_size,
        data_toggle: false,
        active: false,
    };

    build_interrupt_qh(&transfer);
    build_interrupt_qtd(&transfer);

    // Link QH into frame list so the HC polls it.
    link_qh_to_frame_list(ctrl, slot, qh_phys)?;

    transfer.active = true;
    unsafe {
        INTERRUPT_TRANSFERS[index] = Some(transfer);
    }

    crate::kprintln!(
        "[USB INT] Interrupt IN polling: dev={}, ep={:#04x}, slot={}, interval={}",
        device_address, endpoint_address, slot, interval
    );

    Ok(index)
}

/// Poll all interrupt transfers for completion.
///
/// Should be called periodically (e.g., on each syscall dispatch).
/// When a qTD completes with data, the data is copied and delivered to
/// `hid_process_input()`, then the qTD is re-submitted for the next poll.
pub fn uhci_interrupt_poll() {
    unsafe {
        for i in 0..INTERRUPT_TRANSFERS.len() {
            let transfer = match INTERRUPT_TRANSFERS[i].as_mut() {
                Some(t) => t,
                None => continue,
            };
            if !transfer.active {
                continue;
            }

            // Check qTD completion (Active bit cleared by HC).
            let token = unsafe { read_volatile(&(*transfer.qtd_virt).token) };
            if token & QTD_TOKEN_ACTIVE != 0 {
                // Not yet completed; HC will process when it reaches this slot.
                continue;
            }

            // Check for errors.
            if token & (QTD_TOKEN_HALTED | QTD_TOKEN_STALL | QTD_TOKEN_BABBLE) != 0 {
                crate::kprintln!(
                    "[USB INT] Error on dev={}: token={:#010x}",
                    transfer.device_address, token
                );
                // Re-submit anyway to recover.
                build_interrupt_qtd(transfer);
                continue;
            }

            // Actual bytes transferred (bits [10:0] of token).
            let actual_length = (token & 0x0FFF) as usize;

            if actual_length > 0 && actual_length <= INTERRUPT_MAX_PACKET {
                // Copy data from DMA buffer.
                let mut data = [0u8; INTERRUPT_MAX_PACKET];
                unsafe {
                    for j in 0..actual_length {
                        data[j] = transfer.data_virt.add(j).read();
                    }
                }

                // Toggle data PID for next transaction.
                transfer.data_toggle = !transfer.data_toggle;

                // Deliver to HID input processor.
                hid_process_input(i, &data[..actual_length]);
            }

            // Re-submit qTD for next polling cycle.
            build_interrupt_qtd(transfer);
        }
    }
}
