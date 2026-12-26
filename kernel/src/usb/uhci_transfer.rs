//! UHCI Queue Head (QH) and Queue Transfer Descriptor (qTD) support.
//!
//! Implements USB control transfers over UHCI using QH/qTD chains:
//! SETUP -> DATA -> STATUS transactions.
//!
//! Hardware layouts follow the UHCI 1.1 specification:
//! - qTD (16 bytes): link, status, token, buffer.
//! - QH (8 bytes of hardware fields + 16-byte overlay area): link, element.
//!
//! All descriptors are 16-byte aligned and live in DMA-accessible physical
//! memory allocated from the kernel frame allocator.

use crate::memory::frame::phys_to_virt;
use crate::usb::uhci::{alloc_dma_frame, uhci_controller, FRAME_LIST_SIZE, UhciController};
use core::ptr::{read_volatile, write_volatile};

// ---------------------------------------------------------------------------
// UHCI QH / qTD constants
// ---------------------------------------------------------------------------

/// Stride between descriptors in a DMA page (keeps 16-byte alignment and
/// leaves room for the QH overlay written by the host controller).
pub(crate) const DESC_SIZE: usize = 32;

// Link pointer bits.
pub(crate) const LINK_PTR_T: u32 = 1 << 0; // Terminate
pub(crate) const LINK_PTR_QH: u32 = 1 << 1; // Link type: 1 = QH, 0 = qTD
pub(crate) const LINK_PTR_DEPTH: u32 = 1 << 2; // Depth-first traversal

// Frame list entry type bits (same Link Pointer format as QH/qTD).
pub(crate) const FRAME_LIST_TYPE_QH: u32 = 0x2; // QH select (bit 1)
pub(crate) const FRAME_LIST_TYPE_TERM: u32 = 0x1; // Terminate (bit 0)

// qTD status bits (dword 1).
pub(crate) const QTD_STATUS_ACTIVE: u32 = 1 << 23;
pub(crate) const QTD_STATUS_STALLED: u32 = 1 << 22;
pub(crate) const QTD_STATUS_DBUFERR: u32 = 1 << 21;
pub(crate) const QTD_STATUS_BABBLE: u32 = 1 << 20;
pub(crate) const QTD_STATUS_NAK: u32 = 1 << 19;
pub(crate) const QTD_STATUS_CRCTIMEO: u32 = 1 << 18;
pub(crate) const QTD_STATUS_BITSTUFF: u32 = 1 << 17;
pub(crate) const QTD_STATUS_ACTLEN_MASK: u32 = 0x7FF;
pub(crate) const QTD_STATUS_C_ERR_SHIFT: u32 = 27;

/// Status bits that indicate a failed transfer.
pub(crate) const QTD_STATUS_ERROR_MASK: u32 =
    QTD_STATUS_STALLED | QTD_STATUS_DBUFERR | QTD_STATUS_BABBLE | QTD_STATUS_CRCTIMEO
        | QTD_STATUS_BITSTUFF;

// qTD token fields (dword 2).
pub(crate) const QTD_TOKEN_PID_MASK: u32 = 0xFF;
pub(crate) const QTD_TOKEN_PID_SETUP: u32 = 0x2D;
pub(crate) const QTD_TOKEN_PID_IN: u32 = 0x69;
pub(crate) const QTD_TOKEN_PID_OUT: u32 = 0xE1;
pub(crate) const QTD_TOKEN_DEVADDR_SHIFT: u32 = 8;
pub(crate) const QTD_TOKEN_ENDPOINT_SHIFT: u32 = 15;
pub(crate) const QTD_TOKEN_TOGGLE: u32 = 1 << 19;
pub(crate) const QTD_TOKEN_MAXLEN_SHIFT: u32 = 21;
pub(crate) const QTD_TOKEN_MAXLEN_MASK: u32 = 0x7FF;

// Buffer pointer masks.
pub(crate) const BUFFER_PTR_PAGE_MASK: u32 = 0xFFFF_F000;
pub(crate) const BUFFER_PTR_OFFSET_MASK: u32 = 0x0000_0FFF;

// Maximum polling iterations while waiting for qTD completion.
const MAX_POLL_ITERATIONS: u64 = 1_000_000;

// ---------------------------------------------------------------------------
// Descriptor structures
// ---------------------------------------------------------------------------

/// Queue Head (QH) hardware fields. The host controller also uses the
/// following 16 bytes as a qTD overlay, so a QH occupies 32 bytes of the
/// descriptor pool even though only these fields are initialized here.
#[repr(C, align(16))]
pub(crate) struct Qh {
    /// Next QH in the schedule | QH/T bits.
    pub(crate) link: u32,
    /// First qTD physical address (updated by the HC).
    pub(crate) element: u32,
}

/// Queue Transfer Descriptor (qTD) - 16 bytes.
#[repr(C, align(16))]
pub(crate) struct Qtd {
    /// Next qTD physical address | T bit.
    pub(crate) link: u32,
    /// Status: Active/error bits, C_ERR and actual length.
    pub(crate) status: u32,
    /// Token: PID, device address, endpoint, toggle and expected length.
    pub(crate) token: u32,
    /// Buffer page base [31:12] | offset [11:0].
    pub(crate) buffer: u32,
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
    /// Dedicated page for the 8-byte SETUP packet.
    setup_phys: u64,
    setup_virt: *mut u8,
    data_phys: u64,
    data_virt: *mut u8,
    data_len: usize,
}

// ---------------------------------------------------------------------------
// Descriptor helpers
// ---------------------------------------------------------------------------

/// Physical address as a link pointer to a qTD (no type bits).
pub(crate) fn td_link_ptr(phys_addr: u64) -> u32 {
    (phys_addr & 0xFFFF_FFF0) as u32
}

/// Physical address as a link pointer to a QH (QH bit set).
pub(crate) fn qh_link_ptr(phys_addr: u64) -> u32 {
    ((phys_addr & 0xFFFF_FFF0) as u32) | LINK_PTR_QH
}

/// Build a frame list entry from a physical address.
///
/// Uses the UHCI Link Pointer format: bit 0 = Terminate, bit 1 = Queue Head
/// (0 = isochronous TD, 1 = QH).
pub(crate) fn frame_list_entry(phys_addr: u64, terminate: bool) -> u32 {
    let addr = (phys_addr & 0xFFFF_FFF0) as u32;
    if terminate {
        addr | FRAME_LIST_TYPE_TERM
    } else {
        addr | FRAME_LIST_TYPE_QH
    }
}

/// Build a buffer pointer from a physical address and byte offset.
pub(crate) fn buffer_page_ptr(phys_addr: u64, offset: u16) -> u32 {
    let page = (phys_addr & BUFFER_PTR_PAGE_MASK as u64) as u32;
    let off = (offset as u32) & BUFFER_PTR_OFFSET_MASK;
    page | off
}

/// Encode an expected transfer length (stored as `length - 1`).
///
/// Zero length is encoded as 0x7FF, the conventional "no data" value.
/// UHCI TD tokens have an 11-bit length field, so lengths above 2047 are
/// clamped to 2047; callers must split larger transfers into multiple TDs.
pub(crate) fn expected_len(len: usize) -> u32 {
    let len = len.min(2047);
    (((len as u32).wrapping_sub(1)) & QTD_TOKEN_MAXLEN_MASK) << QTD_TOKEN_MAXLEN_SHIFT
}

/// Build a qTD token dword.
pub(crate) fn td_token(
    pid: u32,
    device_address: u8,
    endpoint: u8,
    data_toggle: bool,
    len: usize,
) -> u32 {
    (pid & QTD_TOKEN_PID_MASK)
        | (((device_address as u32) & 0x7F) << QTD_TOKEN_DEVADDR_SHIFT)
        | (((endpoint as u32) & 0x0F) << QTD_TOKEN_ENDPOINT_SHIFT)
        | if data_toggle { QTD_TOKEN_TOGGLE } else { 0 }
        | expected_len(len)
}

/// Allocate one 4 KiB frame and return (physical, virtual) address.
///
/// The physical address must stay below 4 GiB because UHCI performs 32-bit
/// DMA; the frame allocator's DMA zone helper enforces that.
fn alloc_transfer_frame() -> Result<(u64, *mut u8), &'static str> {
    let phys = alloc_dma_frame().ok_or("USB: out of memory for transfer descriptor")?;
    let virt = phys_to_virt(phys) as *mut u8;
    Ok((phys, virt))
}

/// Allocate and zero-initialize DMA memory for a control transfer.
fn allocate_transfer_memory(data_len: usize) -> Result<TransferMemory, &'static str> {
    if data_len > 4096 {
        return Err("USB: control transfer data stage too large");
    }

    // QH + 3 qTDs fit in one 4 KiB frame.
    let (desc_phys, desc_virt) = alloc_transfer_frame()?;

    // Dedicated page for the SETUP packet: it must stay intact while the
    // optional DATA stage uses its own buffer.
    let (setup_phys, setup_virt) = alloc_transfer_frame()?;

    // Data buffer page, only needed when the transfer has a data stage.
    let (data_phys, data_virt) = if data_len > 0 {
        alloc_transfer_frame()?
    } else {
        (0, core::ptr::null_mut())
    };

    unsafe {
        core::ptr::write_bytes(desc_virt, 0, DESC_SIZE * 4);
        core::ptr::write_bytes(setup_virt, 0, 8);
        if data_len > 0 {
            core::ptr::write_bytes(data_virt, 0, data_len);
        }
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
        setup_phys,
        setup_virt,
        data_phys,
        data_virt,
        data_len,
    })
}

/// Initial qTD status: active with maximum error retries.
pub(crate) fn active_status() -> u32 {
    QTD_STATUS_ACTIVE | (3 << QTD_STATUS_C_ERR_SHIFT)
}

/// Build the SETUP qTD for a control transfer.
fn build_setup_qtd(
    mem: &TransferMemory,
    setup_bytes: &[u8; 8],
    device_address: u8,
    next_qtd_phys: u64,
) {
    unsafe {
        for i in 0..8 {
            mem.setup_virt.add(i).write(setup_bytes[i]);
        }
    }

    let qtd = Qtd {
        link: td_link_ptr(next_qtd_phys),
        status: active_status(),
        token: td_token(QTD_TOKEN_PID_SETUP, device_address, 0, false, 8),
        buffer: buffer_page_ptr(mem.setup_phys, 0),
    };
    unsafe { write_volatile(mem.setup_qtd_virt, qtd); }
}

/// Build the DATA qTD for a control transfer (skipped if data_len == 0).
fn build_data_qtd(
    mem: &TransferMemory,
    device_address: u8,
    is_in: bool,
    data: &[u8],
) {
    if mem.data_len == 0 {
        return;
    }

    // Copy OUT data to the DMA buffer.
    if !is_in {
        unsafe {
            for i in 0..mem.data_len {
                mem.data_virt.add(i).write(data[i]);
            }
        }
    }

    let pid = if is_in { QTD_TOKEN_PID_IN } else { QTD_TOKEN_PID_OUT };
    let qtd = Qtd {
        link: td_link_ptr(mem.status_qtd_phys),
        status: active_status(),
        token: td_token(pid, device_address, 0, true, mem.data_len),
        buffer: buffer_page_ptr(mem.data_phys, 0),
    };
    unsafe { write_volatile(mem.data_qtd_virt, qtd); }
}

/// Build the STATUS qTD for a control transfer.
fn build_status_qtd(mem: &TransferMemory, device_address: u8, is_in: bool) {
    // STATUS uses the opposite direction of DATA.
    let pid = if is_in { QTD_TOKEN_PID_OUT } else { QTD_TOKEN_PID_IN };
    let qtd = Qtd {
        link: LINK_PTR_T,
        status: active_status(),
        token: td_token(pid, device_address, 0, true, 0),
        buffer: 0,
    };
    unsafe { write_volatile(mem.status_qtd_virt, qtd); }
}

/// Build the QH linking to the first qTD (SETUP).
fn build_qh(mem: &TransferMemory) {
    let qh = Qh {
        link: LINK_PTR_T, // self-terminating QH link
        element: td_link_ptr(mem.setup_qtd_phys),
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
            let status = unsafe { read_volatile(&(*qtd_ptr).status) };
            if status & QTD_STATUS_ACTIVE == 0 {
                break;
            }
            crate::arch::pause();
        }
        let status = unsafe { read_volatile(&(*qtd_ptr).status) };
        if status & QTD_STATUS_ACTIVE != 0 {
            return Err("USB: qTD timeout");
        }
        if status & QTD_STATUS_ERROR_MASK != 0 {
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

/// Saved frame list entries while a control transfer QH is spliced into every
/// frame slot. Kept in BSS (4 KiB) to avoid a large kernel stack buffer.
static mut SAVED_FRAME_LIST: [u32; FRAME_LIST_SIZE] = [0; FRAME_LIST_SIZE];

/// Link the control QH into every frame list entry.
///
/// UHCI services the schedule entry of the current frame only, so a QH placed
/// in a single slot would be reached once per second. Saving every entry lets
/// `restore_frame_list` put the interrupt schedule back afterwards.
fn link_qh_all_frames(ctrl: &UhciController, qh_phys: u64) {
    let virt = ctrl.frame_list_virt();
    let entry = frame_list_entry(qh_phys, false);
    for i in 0..FRAME_LIST_SIZE {
        unsafe {
            SAVED_FRAME_LIST[i] = read_volatile(virt.add(i));
            write_volatile(virt.add(i), entry);
        }
    }
}

/// Restore every frame list entry saved by `link_qh_all_frames`.
fn restore_frame_list(ctrl: &UhciController) {
    let virt = ctrl.frame_list_virt();
    for i in 0..FRAME_LIST_SIZE {
        unsafe {
            write_volatile(virt.add(i), SAVED_FRAME_LIST[i]);
        }
    }
}

/// Submit a USB control transfer over UHCI QTD/QH.
///
/// Transaction sequence: SETUP -> DATA (IN/OUT) -> STATUS (opposite direction).
/// Blocks until all transactions complete or an error occurs.
///
/// `device_address` is the USB address assigned to the target device (0 before
/// SET_ADDRESS). The controller must already be started.
pub fn uhci_control_transfer(
    device_address: u8,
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

    let mem = allocate_transfer_memory(data_len)?;

    // Build qTD chain: SETUP -> DATA -> STATUS (or SETUP -> STATUS).
    let setup_next = if data_len > 0 {
        mem.data_qtd_phys
    } else {
        mem.status_qtd_phys
    };
    build_setup_qtd(&mem, &setup_bytes, device_address, setup_next);
    build_data_qtd(&mem, device_address, is_in, data);
    build_status_qtd(&mem, device_address, is_in);
    build_qh(&mem);

    // Splice the QH into every frame slot so the HC services it every frame.
    link_qh_all_frames(ctrl, mem.qh_phys);

    // Poll for completion.
    let result = poll_qtds_complete(&mem, data_len > 0);

    // Put the interrupt/periodic schedule back.
    restore_frame_list(ctrl);

    // Copy IN data back to caller's buffer.
    if result.is_ok() && is_in && data_len > 0 {
        copy_data_from_buffer(&mem, data);
    }

    result
}
