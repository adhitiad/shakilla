// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Transfer Request Blocks (TRB), TRB rings, the event ring and doorbells.
//!
//! A TRB is 16 bytes: `parameter` (64-bit), `status` (32-bit) and `control`
//! (32-bit). Every ring is an array of TRBs terminated by a Link TRB that
//! points back to the ring base with the Toggle Cycle (TC) bit set, so the
//! host controller flips its cycle state when it wraps.
//!
//! Producer/consumer protocol used here (polled, single CPU):
//! - The producer writes TRBs at `enqueue` with the current cycle bit.
//! - The controller consumes them and toggles its cycle state on wrap.
//! - After every doorbell ring the producer refreshes the Link TRB's cycle
//!   bit to the current state; a wrap caused by this doorbell therefore
//!   leaves the Link consistent with the state the controller sees next.
//! - Unused TRB slots stay zero. Before the first wrap the cycle state is 1,
//!   so zero TRBs (cycle 0) block the controller; after a wrap every slot has
//!   been written at least once, so no zero TRB can be mistaken for a valid
//!   one while the cycle state is 0.

use super::regs;

/// TRB size in bytes.
pub const TRB_SIZE: usize = 16;
/// TRBs per 4 KiB ring page.
pub const TRBS_PER_PAGE: usize = 4096 / TRB_SIZE;
/// Command ring size in TRBs (the last slot is the Link TRB).
pub const CMD_RING_TRBS: usize = 16;
/// EP0 ring size in TRBs (the last slot is the Link TRB).
pub const EP0_RING_TRBS: usize = 16;
/// Endpoint transfer ring size in TRBs (the last slot is the Link TRB).
pub const EP_RING_TRBS: usize = 16;

// TRB control field bits.
pub const TRB_CYCLE: u32 = 1 << 0;
pub const TRB_LINK_TC: u32 = 1 << 1;
pub const TRB_CHAIN: u32 = 1 << 4;
pub const TRB_IOC: u32 = 1 << 5;
pub const TRB_IDT: u32 = 1 << 6;
pub const TRB_DIR_IN: u32 = 1 << 16;
/// TRB type field shift (bits 15:10 of the control dword).
pub const TRB_TYPE_SHIFT: u32 = 10;

// Command TRB types.
pub const TRB_ENABLE_SLOT: u32 = 9;
pub const TRB_ADDRESS_DEVICE: u32 = 11;
pub const TRB_CONFIGURE_ENDPOINT: u32 = 12;
#[allow(dead_code)]
pub const TRB_NOOP: u32 = 23;

// Transfer TRB types.
pub const TRB_NORMAL: u32 = 1;
pub const TRB_SETUP: u32 = 2;
pub const TRB_DATA: u32 = 3;
pub const TRB_STATUS: u32 = 4;
pub const TRB_LINK: u32 = 6;

// Event TRB types.
pub const EVENT_TRANSFER: u32 = 32;
pub const EVENT_COMMAND_COMPLETE: u32 = 33;
pub const EVENT_PORT_STATUS: u32 = 34;
#[allow(dead_code)]
pub const EVENT_HOST_CONTROLLER: u32 = 37;

// Command/transfer completion codes (event status bits 31:24).
pub const CC_SUCCESS: u32 = 1;
pub const CC_SHORT_PACKET: u32 = 13;

/// One Transfer Request Block.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Trb {
    /// Parameter field: setup packet, buffer address, ring pointer or
    /// command-specific payload.
    pub parameter: u64,
    /// Status/length field: transfer length (bits 16:0), interrupter target
    /// (bits 31:22) or completion code (bits 31:24 of an event).
    pub status: u32,
    /// Control field: type (bits 15:10), slot id (bits 31:24), flags and the
    /// cycle bit.
    pub control: u32,
}

/// Encode a TRB control dword: type, slot id and the current cycle bit.
pub const fn trb_control(trb_type: u32, slot_id: u8, cycle: u32) -> u32 {
    (trb_type << TRB_TYPE_SHIFT) | ((slot_id as u32) << 24) | cycle
}

/// Decode the TRB type from a control dword.
pub const fn trb_type(control: u32) -> u32 {
    (control >> TRB_TYPE_SHIFT) & 0x3F
}

/// One TRB ring: command ring or an endpoint's transfer ring.
///
/// The ring lives in a dedicated zeroed 4 KiB DMA frame; `link` is the index
/// of the terminating Link TRB and the producer never writes it through
/// [`TrbRing::reserve`].
pub struct TrbRing {
    /// Physical base of the ring page (DMA-visible).
    pub phys: u64,
    /// Virtual pointer to the ring TRBs.
    pub virt: *mut Trb,
    /// Next TRB slot the producer may write.
    pub enqueue: usize,
    /// Current cycle state (0 or 1); matches the controller's cycle state.
    pub cycle: u32,
    /// Index of the terminating Link TRB.
    pub link: usize,
}

impl TrbRing {
    /// An unusable placeholder for slots that have no ring allocated yet.
    /// Never handed to the controller; `slot_id` gating prevents use.
    pub const fn empty() -> Self {
        Self {
            phys: 0,
            virt: core::ptr::null_mut(),
            enqueue: 0,
            cycle: 1,
            link: EP0_RING_TRBS - 1,
        }
    }

    /// Initialize a ring over a zeroed DMA frame: write the Link TRB and
    /// reset the producer state.
    pub fn new(phys: u64, virt: *mut Trb, trbs: usize) -> Self {
        let link = trbs - 1;
        // SAFETY: `virt` points at `trbs` zeroed TRBs inside the freshly
        // allocated frame; the Link TRB write stays inside the frame.
        unsafe {
            let link_trb = virt.add(link);
            (*link_trb).parameter = phys;
            (*link_trb).status = 0;
            (*link_trb).control = trb_control(TRB_LINK, 0, 1) | TRB_LINK_TC;
        }
        Self {
            phys,
            virt,
            enqueue: 0,
            cycle: 1,
            link,
        }
    }

    /// Reserve the next TRB slot, wrapping to the ring base when the Link
    /// TRB is reached. Returns the slot index to write.
    pub fn reserve(&mut self) -> usize {
        if self.enqueue >= self.link {
            // Wrap: the next generation uses the opposite cycle state. The
            // Link TRB keeps the old state until the controller passes it on
            // the next doorbell ring; `refresh_link` fixes it afterwards.
            self.cycle ^= 1;
            self.enqueue = 0;
        }
        let idx = self.enqueue;
        self.enqueue += 1;
        idx
    }

    /// Write a TRB into the reserved slot with the current cycle state.
    ///
    /// # Safety
    /// `idx` must be the value returned by [`TrbRing::reserve`] and inside
    /// the ring page.
    pub unsafe fn write_trb(&self, idx: usize, parameter: u64, status: u32, control: u32) {
        // SAFETY: the caller guarantees `idx < link`; `virt` spans the whole
        // ring page and the cycle bit is ORed into `control` here.
        unsafe {
            let trb = self.virt.add(idx);
            (*trb).parameter = parameter;
            (*trb).status = status;
            (*trb).control = control | self.cycle;
        }
    }

    /// Refresh the Link TRB cycle bit after a doorbell ring.
    pub fn refresh_link(&mut self) {
        // SAFETY: `link` indexes inside the ring page; only the cycle bit is
        // rewritten, the link target and TC bit stay unchanged.
        unsafe {
            let link_trb = self.virt.add(self.link);
            (*link_trb).control = ((*link_trb).control & !TRB_CYCLE) | self.cycle;
        }
    }
}

/// Event ring state: one interrupter's ring plus its segment table.
pub struct EvRing {
    /// Physical base of the Event Ring Segment Table (a single entry).
    #[allow(dead_code)]
    pub erst_phys: u64,
    /// Physical base of the event ring itself.
    pub ring_phys: u64,
    /// Virtual pointer to the event ring TRBs.
    pub ring_virt: *mut Trb,
    /// Ring size in TRBs (16..4096 per the controller requirement).
    pub size: usize,
    /// Consumer index (next TRB slot to inspect).
    pub dequeue: usize,
    /// Cycle state expected for the current generation of events.
    pub cycle: u32,
}

/// One decoded event ring entry.
#[derive(Clone, Copy)]
pub struct EvEntry {
    /// TRB pointer: address of the TRB that caused the event (transfer and
    /// command completion events).
    pub ptr: u64,
    /// Completion code (event status bits 31:24).
    pub ccode: u32,
    /// Residual transfer length (event status bits 23:0). For a Normal TRB
    /// completion this is the requested length minus the bytes transferred.
    pub residual: u32,
    /// Event type (bits 15:10 of the control dword).
    pub ev_type: u32,
    /// Slot id (bits 31:24 of the control dword).
    pub slot: u8,
    /// Endpoint id (bits 23:16 of the control dword).
    pub epid: u8,
}

impl EvRing {
    /// An unusable placeholder before the event ring is allocated.
    pub const fn empty() -> Self {
        Self {
            erst_phys: 0,
            ring_phys: 0,
            ring_virt: core::ptr::null_mut(),
            size: 0,
            dequeue: 0,
            cycle: 1,
        }
    }

    /// Create an event ring over a zeroed DMA frame and program its segment
    /// table entry. The caller writes ERSTSZ/ERSTBA/ERDP afterwards.
    pub fn new(erst_phys: u64, ring_phys: u64, ring_virt: *mut Trb, size: usize) -> Self {
        // Segment table entry: 64-bit ring base, size in TRBs, reserved.
        // SAFETY: `erst_phys` is a freshly allocated zeroed frame; the first
        // 16-byte entry fits inside it.
        unsafe {
            let erst = crate::memory::frame::phys_to_virt(erst_phys) as *mut u32;
            *erst = ring_phys as u32;
            *erst.add(1) = (ring_phys >> 32) as u32;
            *erst.add(2) = size as u32;
            *erst.add(3) = 0;
        }
        Self {
            erst_phys,
            ring_phys,
            ring_virt,
            size,
            dequeue: 0,
            cycle: 1,
        }
    }

    /// Read the event at the consumer index if it belongs to the current
    /// cycle generation. Advances the consumer past consumed entries.
    pub fn next_entry(&mut self) -> Option<EvEntry> {
        // SAFETY: `dequeue < size` always holds; `ring_virt` spans the whole
        // ring page. The controller only writes TRBs whose cycle bit matches
        // the generation it is producing, so the cycle check is sound.
        let trb = unsafe { &*self.ring_virt.add(self.dequeue) };
        if trb.control & TRB_CYCLE != self.cycle {
            return None;
        }
        let entry = EvEntry {
            ptr: trb.parameter,
            ccode: (trb.status >> 24) & 0xFF,
            residual: trb.status & 0x00FF_FFFF,
            ev_type: trb_type(trb.control),
            slot: (trb.control >> 24) as u8,
            epid: (trb.control >> 16) as u8,
        };
        self.dequeue += 1;
        if self.dequeue >= self.size {
            self.dequeue = 0;
            self.cycle ^= 1;
        }
        Some(entry)
    }

    /// Physical address of the consumer slot, written back to ERDP.
    pub fn erdp_addr(&self) -> u64 {
        self.ring_phys + TRB_SIZE as u64 * self.dequeue as u64
    }
}

/// Ring the command doorbell (doorbell 0, value 0) and refresh the Link TRB.
///
/// QEMU processes every queued command synchronously during this write and
/// posts the completion events to the event ring.
pub fn ring_command_doorbell(db_base: u64, ring: &mut TrbRing) {
    regs::write32(db_base, regs::DB_COMMAND, 0);
    ring.refresh_link();
}

/// Ring a slot doorbell with the endpoint id to kick an endpoint ring, then
/// refresh the ring's Link TRB cycle bit (mirrors [`ring_command_doorbell`]).
///
/// QEMU processes the queued transfer synchronously for emulated devices;
/// completion is still confirmed through the event ring. The Link refresh
/// matters when the ring wraps: the controller follows the Link only when its
/// cycle bit matches the controller cycle state, so it must track the
/// producer's current state after every kick.
pub fn ring_slot_doorbell(db_base: u64, slot: u8, epid: u32, ring: &mut TrbRing) {
    let offset = regs::DB_COMMAND + regs::DB_SLOT_STRIDE * slot as u64;
    regs::write32(db_base, offset, epid);
    ring.refresh_link();
}