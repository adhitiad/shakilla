//! UHCI Queue Head (QH) and Queue Transfer Descriptor (qTD) support.
//!
//! Implements USB control transfers over UHCI using QH/qTD chains:
//! SETUP -> DATA -> STATUS transactions.
//!
//! All descriptor structures are 32 bytes and 32-byte aligned per the UHCI
//! specification. They live in DMA-accessible physical memory allocated from
//! the kernel frame allocator.

use crate::arch::hlt;
use crate::memory::frame::{alloc_frame, phys_to_virt};
use crate::usb::uhci::{
    FRAME_LIST_SIZE, UhciController, uhci_controller,
};
use core::ptr::{read_volatile, write_volatile};

// ---------------------------------------------------------------------------
// UHCI QH / qTD constants
// ---------------------------------------------------------------------------

/// QH and qTD size in bytes (32 each), 32-byte aligned.
pub(crate) const DESC_SIZE: usize = 32;

// QH Link Pointer bits.
pub(crate) const LINK_PTR_T: u32 = 1 << 0;   // Terminate
pub(crate) const LINK_PTR_LT: u32 = 1 << 1;  // Link Type: 0=QH, 1=isochronous TD

// Frame list entry type bits (bits [1:0]).
pub(crate) const FRAME_LIST_TYPE_QH: u32 = 1;
pub(crate) const FRAME_LIST_TYPE_TERM: u32 = 3;

// qTD Token bit positions.
pub(crate) const QTD_TOKEN_ACTIVE: u32 = 1 << 31;
pub(crate) const QTD_TOKEN_HALTED: u32 = 1 << 30;
pub(crate) const QTD_TOKEN_DATA_BUF_ERR: u32 = 1 << 29;
pub(crate) const QTD_TOKEN_BABBLE: u32 = 1 << 28;
pub(crate) const QTD_TOKEN_STALL: u32 = 1 << 27;
pub(crate) const QTD_TOKEN_ERROR_COUNT_SHIFT: u32 = 24;
pub(crate) const QTD_TOKEN_DATA_TOGGLE: u32 = 1 << 23;
pub(crate) const QTD_TOKEN_PID_SHIFT: u32 = 16;
pub(crate) const QTD_TOKEN_PID_SETUP: u32 = 0x3 << 16;
pub(crate) const QTD_TOKEN_PID_IN: u32 = 0x2 << 16;
pub(crate) const QTD_TOKEN_PID_OUT: u32 = 0x1 << 16;
pub(crate) const QTD_TOKEN_LENGTH_MASK: u32 = 0x0FFF;

// Buffer page pointer masks.
pub(crate) const BUFFER_PTR_PAGE_MASK: u32 = 0xFFFF_F000;
pub(crate) const BUFFER_PTR_OFFSET_MASK: u32 = 0x0000_0FFF;

// Maximum polling iterations while waiting for qTD completion.
const MAX_POLL_ITERATIONS: u64 = 1_000_000;

// ---------------------------------------------------------------------------
// Descriptor structures
// ---------------------------------------------------------------------------

/// Queue Head (QH) - 32 bytes, 32-byte aligned.
#[repr(C, align(32))]
pub(crate) struct Qh {
    /// Next QH / isochronous TD physical address.
    pub(crate) link_ptr: u32,
    /// First qTD physical address.
    pub(crate) element_ptr: u32,
    /// Current qTD token (overlay, updated by HC).
    pub(crate) token: u32,
    /// Current qTD buffer page 0 (overlay).
    pub(crate) buffer_page_0: u32,
    /// Overlay.
    pub(crate) buffer_page_1: u32,
    /// Overlay.
    pub(crate) buffer_page_2: u32,
    /// Overlay.
    pub(crate) buffer_page_3: u32,
    /// Overlay.
    pub(crate) buffer_page_4: u32,
}

/// Queue Transfer Descriptor (qTD) - 32 bytes, 32-byte aligned.
#[repr(C, align(32))]
pub(crate) struct Qtd {
    /// Next qTD physical address | T bit.
    pub(crate) next_ptr: u32,
    /// Alternate next qTD | T bit.
    pub(crate) alt_next_ptr: u32,
    /// Status and control.
    pub(crate) token: u32,
    /// Page base [31:12] | offset [11:0].
    pub(crate) buffer_page_0: u32,
    pub(crate) buffer_page_1: u32,
    pub(crate) buffer_page_2: u32,
    pub(crate) buffer_page_3: u32,
    pub(crate) buffer_page_4: u32,
}

/// DMA memory allocated for one control transfer.
struct TransferMemory {
    qh_phys: u64,
    qh_virt: *mut Qh,
    setup_qtd_phys: u64,
    setup_qtd_virt: *mut Qtd,
    data_qtd_phys: u64,
    data_qtd_virt: *mut Qtd,
    status_qtd_phys: u64,
    status_qtd_virt: *mut Qtd,
    data_phys: u64,
    data_virt: *mut u8,
    data_len: usize,
}

/// Build a QH link pointer from a physical address.
pub(crate) fn qh_link_ptr(phys_addr: u64, terminate: bool) -> u32 {
    let addr = (phys_addr & 0xFFFF_FFFC) as u32; // 32-byte aligned physical
    let mut val = addr;
    if terminate {
        val |= LINK_PTR_T;
    }
    // LT=0 means this is a QH link pointer (default).
    val
}

/// Build a frame list entry from a physical address.
///
/// Frame list entry bits [1:0]: 00=isochronous TD, 01=QH, 10=FSSTN, 11=terminate.
pub(crate) fn frame_list_entry(phys_addr: u64, terminate: bool) -> u32 {
    let addr = (phys_addr & 0xFFFF_FFFC) as u32;
    if terminate {
        addr | FRAME_LIST_TYPE_TERM
    } else {
        addr | FRAME_LIST_TYPE_QH
    }
}

/// Build a buffer page pointer from a physical address and byte offset.
pub(crate) fn buffer_page_ptr(phys_addr: u64, offset: u16) -> u32 {
    let page = (phys_addr & BUFFER_PTR_PAGE_MASK as u64) as u32;
    let off = (offset as u32) & BUFFER_PTR_OFFSET_MASK;
    page | off
}

/// Allocate one 4 KiB frame and return (physical, virtual) address.
fn alloc_dma_frame() -> Result<(u64, *mut u8), &'static str> {
    let phys = alloc_frame().ok_or("USB: out of memory for transfer descriptor")?;
    let virt = phys_to_virt(phys) as *mut u8;
    Ok((phys, virt))
}

/// Allocate and zero-initialize DMA memory for a control transfer.
fn allocate_transfer_memory(data_len: usize) -> Result<TransferMemory, &'static str> {
    // QH + 3 qTDs fit in one 4 KiB frame (4096 / 32 = 128 entries).
    let (desc_phys, desc_virt) = alloc_dma_frame()?;

    // Data buffer: one page is enough for control transfers (max ~4KB).
    let (data_phys, data_virt) = if data_len > 0 {
        alloc_dma_frame()?
    } else {
        (0, core::ptr::null_mut())
    };

    // Zero the descriptor page.
    unsafe {
        core::ptr::write_bytes(desc_virt, 0, DESC_SIZE * 4);
    }

    // Layout within descriptor page: QH at offset 0, then 3 qTDs.
    let qh_phys = desc_phys;
    let qh_virt = desc_virt as *mut Qh;
    let setup_qtd_phys = desc_phys + DESC_SIZE as u64;
    let setup_qtd_virt = unsafe { desc_virt.add(DESC_SIZE) as *mut Qtd };
    let data_qtd_phys = desc_phys + (DESC_SIZE * 2) as u64;
    let data_qtd_virt = unsafe { desc_virt.add(DESC_SIZE * 2) as *mut Qtd };
    let status_qtd_phys = desc_phys + (DESC_SIZE * 3) as u64;
    let status_qtd_virt = unsafe { desc_virt.add(DESC_SIZE * 3) as *mut Qtd };

    Ok(TransferMemory {
        qh_phys,
        qh_virt,
        setup_qtd_phys,
        setup_qtd_virt,
        data_qtd_phys,
        data_qtd_virt,
        status_qtd_phys,
        status_qtd_virt,
        data_phys,
        data_virt,
        data_len,
    })
}

/// Build the SETUP qTD for a control transfer.
fn build_setup_qtd(mem: &TransferMemory, setup_bytes: &[u8; 8]) {
    // Copy setup packet into buffer page 0 (first 8 bytes of data buffer).
    if mem.data_len > 0 {
        unsafe {
            for i in 0..8 {
                mem.data_virt.add(i).write(setup_bytes[i]);
            }
        }
    }

    let qtd = Qtd {
        next_ptr: qh_link_ptr(mem.data_qtd_phys, false),
        alt_next_ptr: qh_link_ptr(0, true),
        token: QTD_TOKEN_ACTIVE | QTD_TOKEN_PID_SETUP | (8u32 & QTD_TOKEN_LENGTH_MASK),
        buffer_page_0: buffer_page_ptr(mem.data_phys, 0),
        buffer_page_1: 0,
        buffer_page_2: 0,
        buffer_page_3: 0,
        buffer_page_4: 0,
    };
    unsafe { write_volatile(mem.setup_qtd_virt, qtd); }
}

/// Build the DATA qTD for a control transfer (skipped if data_len == 0).
fn build_data_qtd(mem: &TransferMemory, is_in: bool, data: &[u8]) {
    if mem.data_len == 0 {
        return;
    }

    // Copy data to buffer if OUT direction.
    if !is_in {
        unsafe {
            for i in 0..mem.data_len {
                mem.data_virt.add(i).write(data[i]);
            }
        }
    }

    let pid = if is_in { QTD_TOKEN_PID_IN } else { QTD_TOKEN_PID_OUT };
    let qtd = Qtd {
        next_ptr: qh_link_ptr(mem.status_qtd_phys, false),
        alt_next_ptr: qh_link_ptr(0, true),
        token: QTD_TOKEN_ACTIVE
            | QTD_TOKEN_DATA_TOGGLE
            | pid
            | (mem.data_len as u32 & QTD_TOKEN_LENGTH_MASK),
        buffer_page_0: buffer_page_ptr(mem.data_phys, 0),
        buffer_page_1: 0,
        buffer_page_2: 0,
        buffer_page_3: 0,
        buffer_page_4: 0,
    };
    unsafe { write_volatile(mem.data_qtd_virt, qtd); }
}

/// Build the STATUS qTD for a control transfer.
fn build_status_qtd(mem: &TransferMemory, is_in: bool) {
    // STATUS uses the opposite direction of DATA.
    let pid = if is_in { QTD_TOKEN_PID_OUT } else { QTD_TOKEN_PID_IN };
    let qtd = Qtd {
        next_ptr: qh_link_ptr(0, true),
        alt_next_ptr: qh_link_ptr(0, true),
        token: QTD_TOKEN_ACTIVE | QTD_TOKEN_DATA_TOGGLE | pid | 0,
        buffer_page_0: 0,
        buffer_page_1: 0,
        buffer_page_2: 0,
        buffer_page_3: 0,
        buffer_page_4: 0,
    };
    unsafe { write_volatile(mem.status_qtd_virt, qtd); }
}

/// Build the QH linking to the first qTD (SETUP).
fn build_qh(mem: &TransferMemory) {
    let qh = Qh {
        link_ptr: qh_link_ptr(0, true),        // self-terminating QH link
        element_ptr: qh_link_ptr(mem.setup_qtd_phys, false),
        token: 0,
        buffer_page_0: 0,
        buffer_page_1: 0,
        buffer_page_2: 0,
        buffer_page_3: 0,
        buffer_page_4: 0,
    };
    unsafe { write_volatile(mem.qh_virt, qh); }
}

/// Wait for all qTDs in the chain to complete (Active bit cleared).
fn poll_qtds_complete(mem: &TransferMemory, has_data: bool) -> Result<(), &'static str> {
    let qtds: [(*mut Qtd, bool); 3] = [
        (mem.setup_qtd_virt, true),
        (mem.data_qtd_virt, has_data),
        (mem.status_qtd_virt, true),
    ];

    for (qtd_ptr_ref, active) in qtds.iter() {
        if !*active {
            continue;
        }
        let qtd_ptr = *qtd_ptr_ref;
        for _ in 0..MAX_POLL_ITERATIONS {
            let token = unsafe { read_volatile(&(*qtd_ptr).token) };
            if token & QTD_TOKEN_ACTIVE == 0 {
                // Check for errors.
                if token & (QTD_TOKEN_HALTED | QTD_TOKEN_STALL | QTD_TOKEN_BABBLE | QTD_TOKEN_DATA_BUF_ERR) != 0 {
                    return Err("USB: qTD completed with error");
                }
                break;
            }
            hlt();
        }
        // Check final state.
        let token = unsafe { read_volatile(&(*qtd_ptr).token) };
        if token & QTD_TOKEN_ACTIVE != 0 {
            return Err("USB: qTD timeout");
        }
        if token & (QTD_TOKEN_HALTED | QTD_TOKEN_STALL | QTD_TOKEN_BABBLE | QTD_TOKEN_DATA_BUF_ERR) != 0 {
            return Err("USB: qTD completed with error");
        }
    }
    Ok(())
}

/// Copy received data from the DMA buffer back to the caller's slice.
fn copy_data_from_buffer(mem: &TransferMemory, data: &mut [u8]) {
    if mem.data_len == 0 || data.is_empty() {
        return;
    }
    let copy_len = mem.data_len.min(data.len());
    unsafe {
        for i in 0..copy_len {
            data[i] = mem.data_virt.add(i).read();
        }
    }
}

/// Write a QH to a frame list slot.
fn write_frame_list_slot(
    ctrl: &UhciController,
    slot: usize,
    qh_phys: u64,
    terminate: bool,
) -> Result<(), &'static str> {
    if slot >= FRAME_LIST_SIZE {
        return Err("USB: frame list slot out of range");
    }
    let entry = frame_list_entry(qh_phys, terminate);
    let virt = ctrl.frame_list_virt();
    unsafe {
        write_volatile(virt.add(slot), entry);
    }
    Ok(())
}

/// Read a frame list slot's raw value.
fn read_frame_list_slot_raw(ctrl: &UhciController, slot: usize) -> Result<u32, &'static str> {
    if slot >= FRAME_LIST_SIZE {
        return Err("USB: frame list slot out of range");
    }
    let virt = ctrl.frame_list_virt();
    Ok(unsafe { read_volatile(virt.add(slot)) })
}

/// Submit a USB control transfer over UHCI QTD/QH.
///
/// Transaction sequence: SETUP -> DATA (IN/OUT) -> STATUS (opposite direction).
/// Blocks until all transactions complete or an error occurs.
///
/// The controller must already be started (`UhciController::start()` called)
/// before this function is invoked.
pub fn uhci_control_transfer(
    port: u8,
    bm_request_type: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    data: &mut [u8],
) -> Result<(), &'static str> {
    let ctrl = match uhci_controller() {
        Some(c) => c,
        None => return Err("no UHCI controller"),
    };

    // Ensure controller is running.
    if !ctrl.running() {
        ctrl.start()?;
    }

    let is_in = bm_request_type & 0x80 != 0;
    let data_len = data.len();

    // Build setup packet (8 bytes, little-endian fields).
    let setup_bytes: [u8; 8] = [
        bm_request_type,
        b_request,
        w_value as u8,
        (w_value >> 8) as u8,
        w_index as u8,
        (w_index >> 8) as u8,
        data_len as u8,
        (data_len >> 8) as u8,
    ];

    // Allocate DMA memory.
    let mut mem = allocate_transfer_memory(data_len)?;

    // Copy OUT data to buffer before building qTDs.
    if !is_in && data_len > 0 {
        unsafe {
            for i in 0..data_len {
                mem.data_virt.add(i).write(data[i]);
            }
        }
    }

    // Build qTD chain: SETUP -> DATA -> STATUS.
    build_setup_qtd(&mem, &setup_bytes);
    build_data_qtd(&mem, is_in, data);
    build_status_qtd(&mem, is_in);
    build_qh(&mem);

    // Add QH to frame list slot 0 (save original value first).
    let saved_slot = read_frame_list_slot_raw(ctrl, 0)?;
    write_frame_list_slot(ctrl, 0, mem.qh_phys, false)?;

    // Poll for completion.
    let result = poll_qtds_complete(&mem, data_len > 0);

    // Restore original frame list slot value.
    let _ = unsafe {
        write_volatile(ctrl.frame_list_virt().add(0), saved_slot);
    };

    // Copy IN data back to caller's buffer.
    if result.is_ok() && is_in && data_len > 0 {
        copy_data_from_buffer(&mem, data);
    }

    result
}
