//! UHCI isochronous transfer support (iTD scheduling).
//!
//! Provides Isochronous Transfer Descriptor (iTD) structures and helpers to
//! schedule periodic IN transfers in the UHCI frame list. This is the
//! prerequisite for UVC video streaming (isochronous endpoints).
//!
//! Notes:
//! - UHCI iTDs are 32 bytes and use the same link-pointer format as QH/qTD.
//! - Isochronous transfers have no handshake/ACK; errors are reported via
//!   status bits and the packet is not retried by hardware.
//! - This module schedules iTDs in frame list slots; actual UVC stream
//!   decoding/consumption is out of scope.

use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};

use crate::memory::frame::alloc_frame;
use crate::usb::uhci::{uhci_controller, UhciController};

// Link pointer flags (same format as QH/qTD).
const LINK_TERMINATE: u32 = 0x0001;
const LINK_QH: u32 = 0x0002; // depth-first; for iTD use 0 (TD)
const LINK_DEPTH_FIRST: u32 = 0x0004;

// iTD status bits (low byte of dword 1).
const TD_STATUS_ACTIVE: u32 = 1 << 23;
const TD_STATUS_IOC: u32 = 1 << 24;
const TD_STATUS_ISOCHRONOUS: u32 = 1 << 25; // marks iTD as isochronous in UHCI
const TD_STATUS_SPD: u32 = 1 << 29; // short packet detect
const TD_STATUS_ERR_MASK: u32 = 0x00FF_0000; // error bits in status byte

// Token field layout in dword 2 for UHCI TD/iTD:
// bits 0..=6 device address, 7..=10 endpoint, 11..=12 reserved/dir bits in qTD,
// but UHCI token is: PID(8) | Device(7) | Endpoint(4) | DataToggle(1) | MaxLen(11)
// For iTD, dword 2 is: MaxLen(11) | reserved(1) | D(1) | EndPt(4) | DevAddr(7) | PID(8)
const PID_IN: u32 = 0x69;

/// UHCI Isochronous Transfer Descriptor (32 bytes).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct UhciIsoTd {
    /// Link pointer: bits[31:4]=ptr, bit1=QH(0 for TD), bit0=T.
    pub link_ptr: u32,
    /// Status/Control: ActLen(11) | Status(8) | IOC(1) | IOS(1) | LS(1) | C_ERR(2) | SPD(1) | rsvd
    pub status: u32,
    /// Token: MaxLen(11) | rsvd(1) | D(1) | EndPt(4) | DevAddr(7) | PID(8)
    pub token: u32,
    /// Buffer pointer (physical).
    pub buffer_ptr: u32,
}

impl UhciIsoTd {
    pub const fn zeroed() -> Self {
        Self {
            link_ptr: LINK_TERMINATE,
            status: 0,
            token: 0,
            buffer_ptr: 0,
        }
    }

    /// Build token dword for an isochronous IN packet.
    pub fn make_token(dev_addr: u8, endpoint: u8, max_len: u16) -> u32 {
        let max_len_field = ((max_len as u32).wrapping_sub(1)) & 0x7FF; // 0x7FF = 0 bytes? UHCI uses 0x7FF for zero-length
        let actual_max = if max_len == 0 { 0x7FF } else { max_len_field };
        (PID_IN & 0xFF)
            | (((dev_addr as u32) & 0x7F) << 8)
            | (((endpoint as u32) & 0x0F) << 15)
            | ((actual_max & 0x7FF) << 21)
    }

    /// Mark descriptor active and ready for controller.
    pub fn arm(&mut self, dev_addr: u8, endpoint: u8, max_len: u16, buf_phys: u32) {
        self.link_ptr = LINK_TERMINATE;
        self.buffer_ptr = buf_phys;
        self.token = Self::make_token(dev_addr, endpoint, max_len);
        // Active + Isochronous. IOC can be set by caller if needed.
        self.status = TD_STATUS_ACTIVE | TD_STATUS_ISOCHRONOUS;
    }

    pub fn set_ioc(&mut self) {
        self.status |= TD_STATUS_IOC;
    }

    pub fn is_active(&self) -> bool {
        (self.status & TD_STATUS_ACTIVE) != 0
    }

    pub fn has_error(&self) -> bool {
        (self.status & TD_STATUS_ERR_MASK) != 0
    }

    /// Actual length transferred (bits 0..=10), valid when not active.
    pub fn actual_len(&self) -> usize {
        let v = (self.status & 0x7FF) as usize;
        if v == 0x7FF {
            0
        } else {
            v + 1
        }
    }
}

/// A scheduled isochronous IN stream bound to UHCI frame list slots.
pub struct UhciIsoInStream {
    td_phys: u64,
    td_virt: *mut UhciIsoTd,
    buf_phys: u64,
    buf_virt: *mut u8,
    packet_size: u16,
    dev_addr: u8,
    endpoint: u8,
    frame_slots: Vec<u16>, // frame list indices used
}

impl UhciIsoInStream {
    /// Allocate and schedule isochronous IN TDs every `interval` frames.
    ///
    /// `interval` is in UHCI frames (1ms). Typical UVC ISO endpoint bInterval
    /// is 1 (every frame) for full-speed.
    pub fn new(
        dev_addr: u8,
        endpoint: u8,
        packet_size: u16,
        interval: u16,
        slot_count: usize,
    ) -> Result<Self, &'static str> {
        if packet_size == 0 || packet_size > 1023 {
            return Err("UHCI ISO: invalid packet size");
        }
        let interval = if interval == 0 { 1 } else { interval };

        let td_frame = alloc_frame().ok_or("UHCI ISO: out of memory for iTD")?;
        let buf_frame = alloc_frame().ok_or("UHCI ISO: out of memory for ISO buffer")?;
        let td_virt = td_frame as *mut UhciIsoTd;
        let buf_virt = buf_frame as *mut u8;

        // Zero buffers.
        unsafe {
            core::ptr::write_bytes(td_virt as *mut u8, 0, 4096);
            core::ptr::write_bytes(buf_virt, 0, 4096);
        }

        // Build one iTD per slot (simple single-buffer polling design).
        let mut frame_slots = Vec::new();
        let mut td_index = 0usize;
        let max_tds = (4096 / core::mem::size_of::<UhciIsoTd>()).min(slot_count);

        let mut frame: u16 = 0;
        while td_index < max_tds && (frame as usize) < 1024 {
            frame_slots.push(frame);
            unsafe {
                let td = &mut *td_virt.add(td_index);
                *td = UhciIsoTd::zeroed();
                let pkt_buf_phys = (buf_frame + (td_index as u64) * (packet_size as u64)) as u32;
                // Keep buffers inside one page.
                if (td_index + 1) * (packet_size as usize) > 4096 {
                    break;
                }
                td.arm(dev_addr, endpoint, packet_size, pkt_buf_phys);
            }
            td_index += 1;
            frame = frame.saturating_add(interval);
            if frame >= 1024 {
                break;
            }
        }

        if frame_slots.is_empty() {
            return Err("UHCI ISO: no frame slots scheduled");
        }

        Ok(Self {
            td_phys: td_frame,
            td_virt,
            buf_phys: buf_frame,
            buf_virt,
            packet_size,
            dev_addr,
            endpoint,
            frame_slots,
        })
    }

    /// Install scheduled iTDs into the controller frame list.
    ///
    /// # Safety
    /// Caller must ensure the controller frame list is valid and UHCI is
    /// initialized. This writes physical pointers into frame list entries.
    pub unsafe fn install(&self, ctrl: &mut UhciController) -> Result<(), &'static str> {
        let frame_list = ctrl.frame_list_virt();
        if frame_list.is_null() {
            return Err("UHCI ISO: frame list not initialized");
        }

        for (i, slot) in self.frame_slots.iter().enumerate() {
            let td_phys = self.td_phys + (i as u64) * (core::mem::size_of::<UhciIsoTd>() as u64);
            // Link pointer: physical address of iTD, QH=0, T=0.
            let link = (td_phys as u32) & 0xFFFF_FFF0;
            unsafe {
                write_volatile(frame_list.add(*slot as usize), link);
            }
        }
        // Enable isochronous schedule only after TDs are installed.
        ctrl.enable_iso_schedule();
        Ok(())
    }

    /// Poll completed iTDs and copy received data into `out`.
    ///
    /// Returns number of bytes copied. Rearms completed iTDs for continuous
    /// polling (simple ring-less single-page scheme).
    pub fn poll(&self, out: &mut [u8]) -> usize {
        let mut copied = 0usize;
        for (i, _slot) in self.frame_slots.iter().enumerate() {
            unsafe {
                let td = &mut *self.td_virt.add(i);
                if td.is_active() {
                    continue;
                }
                if !td.has_error() {
                    let len = td.actual_len().min(self.packet_size as usize);
                    let src = self.buf_virt.add(i * (self.packet_size as usize));
                    let available = out.len().saturating_sub(copied);
                    let to_copy = len.min(available);
                    if to_copy > 0 {
                        core::ptr::copy_nonoverlapping(src, out.as_mut_ptr().add(copied), to_copy);
                        copied += to_copy;
                    }
                }
                // Re-arm for next frame.
                let pkt_buf_phys = (self.buf_phys + (i as u64) * (self.packet_size as u64)) as u32;
                td.arm(self.dev_addr, self.endpoint, self.packet_size, pkt_buf_phys);
            }
            if copied >= out.len() {
                break;
            }
        }
        copied
    }

    /// Stop stream by terminating frame list entries used by this stream.
    ///
    /// # Safety
    /// Caller must ensure the controller/frame list is valid.
    pub unsafe fn uninstall(&self, ctrl: &mut UhciController) {
        let frame_list = ctrl.frame_list_virt();
        if frame_list.is_null() {
            return;
        }
        for slot in &self.frame_slots {
            unsafe {
                write_volatile(frame_list.add(*slot as usize), LINK_TERMINATE);
            }
        }
        // Caller may re-enable ISO later when another stream is installed.
        ctrl.disable_iso_schedule();
    }
}

/// Convenience: schedule a basic isochronous IN stream on the global UHCI controller.
///
/// This is a low-level building block for UVC streaming; it does not decode frames.
pub fn uhci_iso_schedule_in(
    dev_addr: u8,
    endpoint: u8,
    packet_size: u16,
    interval: u16,
    slot_count: usize,
) -> Result<UhciIsoInStream, &'static str> {
    let stream = UhciIsoInStream::new(dev_addr, endpoint, packet_size, interval, slot_count)?;
    unsafe {
        let ctrl = uhci_controller().ok_or("UHCI ISO: controller not initialized")?;
        stream.install(ctrl)?;
    }
    Ok(stream)
}
