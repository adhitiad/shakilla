// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! USB xHCI (eXtensible Host Controller Interface) driver for USB 3.x.
//!
//! Implements xHCI 1.0 host controller bring-up and EP0 control transfers:
//! PCI discovery, capability parsing, host controller reset, command ring,
//! event ring, device slots, Address Device and polled control transfers.
//!
//! Module map:
//! - [`regs`]: register offsets, bit definitions and MMIO access.
//! - [`ring`]: TRB layout, TRB rings (command + EP0) and the event ring.
//! - [`slot`]: slot/EP0 context layout, root hub port operations and the
//!   Enable Slot / Address Device commands.
//! - [`control`]: EP0 control transfers (SETUP/DATA/STATUS chain).
//! - [`interrupt`]: interrupt IN endpoint rings for HID input polling.
//! - [`enumerate`]: port enumeration and the `XHCI_OK` / `XHCI_FAIL` markers.
//!
//! Completions are polled (no interrupt handler): QEMU processes commands and
//! emulated-device transfers synchronously during the doorbell write, and the
//! event ring is drained right after. This keeps the driver interrupt-free
//! like the rest of the boot-time USB path.

mod control;
mod enumerate;
mod interrupt;
mod regs;
mod ring;
mod slot;

pub use control::xhci_control_transfer;
pub use enumerate::xhci_enumerate_ports;
pub use interrupt::xhci_interrupt_poll;
pub use regs::{XHCI_PROG_IF, XHCI_USB_CLASS, XHCI_USB_SUBCLASS};
pub use slot::{SlotInfo, MAX_TRACKED_SLOTS};

use crate::memory::frame::{alloc_frame_below, phys_to_virt, reserve_contiguous_below};
use crate::usb::uhci::USB_DMA_LIMIT;
use ring::{EvEntry, EvRing, TrbRing};

/// Bit set in the logical USB address of an xHCI-attached device. UHCI owns
/// addresses 1..=N; xHCI devices use `0x80 | slot` so the two never collide.
pub const XHCI_ADDRESS_BIT: u8 = 0x80;

/// True when `address` belongs to an xHCI-attached device.
pub const fn is_xhci_address(address: u8) -> bool {
    address & XHCI_ADDRESS_BIT != 0
}

/// Extract the xHCI slot id from a logical USB address.
pub const fn xhci_slot_from_address(address: u8) -> u8 {
    address & !XHCI_ADDRESS_BIT
}

/// Event ring size in TRBs (one 4 KiB page; the controller accepts 16..4096).
const EV_RING_TRBS: usize = ring::TRBS_PER_PAGE;

/// Bounded wait for a command completion event.
const MAX_CMD_POLL: u64 = 2_000_000;

/// One xHCI host controller instance.
pub struct XhciController {
    pci_bus: u8,
    pci_device: u8,
    pci_function: u8,
    /// BAR0 physical base (capability registers start here).
    pub mmio_base: u64,
    /// Operational register base (`mmio_base + CAPLENGTH`).
    pub op_base: u64,
    /// Runtime register base (`mmio_base + RTSOFF`).
    runtime_base: u64,
    /// Doorbell array base (`mmio_base + DBOFF`).
    pub db_base: u64,
    /// Maximum device slots reported by HCSPARAMS1.
    pub max_slots: u8,
    /// Maximum root hub ports reported by HCSPARAMS1.
    pub max_ports: u8,
    /// Command ring (serialized commands).
    cmd: TrbRing,
    /// Event ring for interrupter 0.
    ev: EvRing,
    /// Shared input context page (rebuilt per Address Device).
    pub ictx_phys: u64,
    pub ictx_virt: *mut u8,
    /// Device Context Base Address Array (one 64-bit pointer per slot).
    dcbaap_phys: u64,
    /// Output context area (64 bytes per slot).
    octx_phys: u64,
    /// Tracked slots; an entry is valid when its `slot_id` matches the index.
    slots: [SlotInfo; MAX_TRACKED_SLOTS],
}

/// Global xHCI controller instance (single host controller for now).
static mut XHCI: Option<XhciController> = None;

/// Get a mutable reference to the xHCI controller if initialized.
pub fn xhci_controller() -> Option<&'static mut XhciController> {
    // SAFETY: single-CPU boot path; `XHCI` is written once by `xhci_init`
    // before any reader runs and is never mutated afterwards. The deferred
    // interior-mutability refactor (TASK-15) replaces this pattern.
    unsafe { XHCI.as_mut() }
}

impl XhciController {
    /// Discover the controller registers and build the instance without
    /// touching hardware yet.
    fn new(
        pci_bus: u8,
        pci_device: u8,
        pci_function: u8,
        mmio_base: u64,
    ) -> Result<Self, &'static str> {
        let caplength =
            (regs::read32(mmio_base, regs::CAP_HCIVERSION) & regs::CAPLENGTH_MASK) as u64;
        if caplength == 0 {
            return Err("xHCI: invalid CAPLENGTH");
        }
        let db_off = regs::read32(mmio_base, regs::CAP_DBOFF) as u64 & !0x3;
        let rts_off = regs::read32(mmio_base, regs::CAP_RTSOFF) as u64 & !0x1f;
        let params1 = regs::read32(mmio_base, regs::CAP_HCSPARAMS1);
        let max_slots = (params1 & regs::HCS_MAX_SLOTS_MASK).max(1) as u8;
        let max_ports = ((params1 >> regs::HCS_MAX_PORTS_SHIFT) & 0x7F).max(1) as u8;

        Ok(Self {
            pci_bus,
            pci_device,
            pci_function,
            mmio_base,
            op_base: mmio_base + caplength,
            runtime_base: mmio_base + rts_off,
            db_base: mmio_base + db_off,
            max_slots,
            max_ports,
            cmd: TrbRing::empty(),
            ev: EvRing::empty(),
            ictx_phys: 0,
            ictx_virt: core::ptr::null_mut(),
            dcbaap_phys: 0,
            octx_phys: 0,
            slots: core::array::from_fn(|_| SlotInfo::empty()),
        })
    }

    /// Full bring-up: reset, allocate rings, program registers, start.
    fn init(&mut self) -> Result<(), &'static str> {
        self.reset_hc()?;
        self.allocate_rings()?;
        self.program_event_ring();
        self.program_dcbaap();
        self.program_operational();
        self.start()?;
        crate::kprintln!(
            "[xHCI] Controller at {:#02x}:{:02x}.{} mmio={:#x} slots={} ports={}",
            self.pci_bus,
            self.pci_device,
            self.pci_function,
            self.mmio_base,
            self.max_slots,
            self.max_ports
        );
        Ok(())
    }

    /// Host controller reset; the bit self-clears when the controller is done.
    fn reset_hc(&mut self) -> Result<(), &'static str> {
        regs::write32(self.op_base, regs::OP_USBCMD, regs::USBCMD_HCRST);
        for _ in 0..100_000 {
            if regs::read32(self.op_base, regs::OP_USBCMD) & regs::USBCMD_HCRST == 0 {
                return Ok(());
            }
            crate::arch::pause();
        }
        Err("xHCI: host controller reset timeout")
    }

    /// Allocate every DMA frame the controller needs (all below 4 GiB).
    fn allocate_rings(&mut self) -> Result<(), &'static str> {
        let cmd_phys = alloc_frame_below(USB_DMA_LIMIT)
            .ok_or("xHCI: out of memory for command ring")?;
        let cmd_virt = phys_to_virt(cmd_phys) as *mut ring::Trb;
        self.cmd = TrbRing::new(cmd_phys, cmd_virt, ring::CMD_RING_TRBS);

        let erst_phys = alloc_frame_below(USB_DMA_LIMIT)
            .ok_or("xHCI: out of memory for event ring segment table")?;
        let ev_phys = alloc_frame_below(USB_DMA_LIMIT)
            .ok_or("xHCI: out of memory for event ring")?;
        let ev_virt = phys_to_virt(ev_phys) as *mut ring::Trb;
        self.ev = EvRing::new(erst_phys, ev_phys, ev_virt, EV_RING_TRBS);

        self.dcbaap_phys = alloc_frame_below(USB_DMA_LIMIT)
            .ok_or("xHCI: out of memory for DCBAAP")?;

        // Output contexts: 64 bytes per slot, contiguous frames.
        let octx_bytes = (self.max_slots as usize + 1) * 64;
        let octx_frames = (octx_bytes + 4095) / 4096;
        self.octx_phys = reserve_contiguous_below(octx_frames, USB_DMA_LIMIT)
            .ok_or("xHCI: out of memory for output contexts")?;

        self.ictx_phys = alloc_frame_below(USB_DMA_LIMIT)
            .ok_or("xHCI: out of memory for input context")?;
        self.ictx_virt = phys_to_virt(self.ictx_phys) as *mut u8;
        Ok(())
    }

    /// Program the event ring segment table, ERSTSZ/ERSTBA and ERDP.
    ///
    /// The ERSTBA-high write makes the controller read the segment table
    /// entry written by [`EvRing::new`], so the ring memory must exist first.
    fn program_event_ring(&mut self) {
        let intr0 = regs::interrupter_offset(0);
        regs::write32(self.runtime_base, intr0 + regs::RT_ERSTSZ, 1);
        regs::write32(
            self.runtime_base,
            intr0 + regs::RT_ERSTBA_LOW,
            self.ev.erst_phys as u32,
        );
        regs::write32(
            self.runtime_base,
            intr0 + regs::RT_ERSTBA_HIGH,
            (self.ev.erst_phys >> 32) as u32,
        );
        let erdp = self.ev.erdp_addr();
        regs::write32(self.runtime_base, intr0 + regs::RT_ERDP_LOW, erdp as u32);
        regs::write32(
            self.runtime_base,
            intr0 + regs::RT_ERDP_HIGH,
            (erdp >> 32) as u32,
        );
    }

    /// Point every DCBAAP entry at its slot's output context area.
    fn program_dcbaap(&mut self) {
        // SAFETY: the DCBAAP frame holds (max_slots+1) 64-bit entries; with
        // max_slots <= 255 that is at most 2048 bytes, inside one page.
        unsafe {
            let dcbaap = phys_to_virt(self.dcbaap_phys) as *mut u64;
            for slot in 0..=(self.max_slots as usize) {
                *dcbaap.add(slot) = self.octx_phys + slot as u64 * 64;
            }
        }
        regs::write32(self.op_base, regs::OP_DCBAAP_LOW, self.dcbaap_phys as u32);
        regs::write32(
            self.op_base,
            regs::OP_DCBAAP_HIGH,
            (self.dcbaap_phys >> 32) as u32,
        );
    }

    /// Program the command ring pointer and the CONFIG register.
    fn program_operational(&mut self) {
        regs::write32(self.op_base, regs::OP_CRCR_LOW, self.cmd.phys as u32);
        regs::write32(
            self.op_base,
            regs::OP_CRCR_HIGH,
            (self.cmd.phys >> 32) as u32,
        );
        regs::write32(self.op_base, regs::OP_CONFIG, self.max_slots as u32);
    }

    /// Set Run/Stop and wait for the controller to leave the halted state.
    fn start(&mut self) -> Result<(), &'static str> {
        regs::write32(self.op_base, regs::OP_USBCMD, regs::USBCMD_RUN);
        for _ in 0..100_000 {
            if regs::read32(self.op_base, regs::OP_USBSTS) & regs::USBSTS_HCH == 0 {
                return Ok(());
            }
            crate::arch::pause();
        }
        Err("xHCI: failed to start controller")
    }

    /// Look up a tracked slot by id.
    pub fn slot(&self, id: u8) -> Option<&SlotInfo> {
        let slot = self.slots.get(id as usize)?;
        if slot.slot_id == id {
            Some(slot)
        } else {
            None
        }
    }

    /// Mutable access to a slot's EP0 ring.
    pub fn ep0_ring(&mut self, id: u8) -> Option<&mut TrbRing> {
        let slot = self.slots.get_mut(id as usize)?;
        if slot.slot_id == id {
            Some(&mut slot.ep0)
        } else {
            None
        }
    }

    /// Record a newly enabled slot and allocate its EP0 ring.
    pub fn init_slot(&mut self, slot_id: u8, port: u8, speed: u32) -> Result<(), &'static str> {
        if slot_id as usize >= MAX_TRACKED_SLOTS {
            return Err("xHCI: slot id out of tracked range");
        }
        let phys =
            alloc_frame_below(USB_DMA_LIMIT).ok_or("xHCI: out of memory for EP0 ring")?;
        let virt = phys_to_virt(phys) as *mut ring::Trb;
        // The frame is zeroed by the allocator; TrbRing::new writes the Link.
        let ep0 = TrbRing::new(phys, virt, ring::EP0_RING_TRBS);
        self.slots[slot_id as usize] = SlotInfo {
            slot_id,
            port,
            speed,
            ep0_ready: false,
            ep0,
        };
        Ok(())
    }

    /// Reset a slot's EP0 ring producer state after (re-)addressing it.
    pub fn reset_ep0_ring(&mut self, id: u8) {
        if let Some(ring) = self.ep0_ring(id) {
            ring.enqueue = 0;
            ring.cycle = 1;
            ring.refresh_link();
        }
    }

    /// Mark a slot's EP0 as ready (an Address Device command succeeded).
    pub fn mark_ep0_ready(&mut self, id: u8) {
        if let Some(slot) = self.slots.get_mut(id as usize) {
            if slot.slot_id == id {
                slot.ep0_ready = true;
            }
        }
    }

    /// Consume the next event ring entry, keeping ERDP current.
    pub fn poll_event(&mut self) -> Option<EvEntry> {
        let entry = self.ev.next_entry()?;
        let erdp = self.ev.erdp_addr();
        let intr0 = regs::interrupter_offset(0);
        regs::write32(self.runtime_base, intr0 + regs::RT_ERDP_LOW, erdp as u32);
        regs::write32(
            self.runtime_base,
            intr0 + regs::RT_ERDP_HIGH,
            (erdp >> 32) as u32,
        );
        Some(entry)
    }

    /// Wait for the next command completion event, skipping port status and
    /// transfer events that may interleave.
    pub fn wait_command(&mut self) -> Result<EvEntry, &'static str> {
        for _ in 0..MAX_CMD_POLL {
            if let Some(entry) = self.poll_event() {
                if entry.ev_type == ring::EVENT_COMMAND_COMPLETE {
                    return Ok(entry);
                }
                // Transfer events for configured interrupt endpoints can
                // interleave with a command completion; deliver them instead
                // of dropping the report.
                if entry.ev_type == ring::EVENT_TRANSFER {
                    interrupt::handle_transfer_event(self.db_base, entry);
                }
                continue;
            }
            crate::arch::pause();
        }
        Err("xHCI: command completion timeout")
    }
}

/// Initialize the xHCI controller found during PCI enumeration.
///
/// Called from `usb::usb_init` before device enumeration. A missing
/// controller is not an error (the system may have no USB 3 host); a
/// controller that fails to initialize prints `XHCI_FAIL`.
pub fn xhci_init() {
    let mut found: Option<(u8, u8, u8, u64)> = None;
    crate::arch::pci::for_each_function(|function| {
        if found.is_some() {
            return;
        }
        if function.base_class != XHCI_USB_CLASS
            || function.sub_class != XHCI_USB_SUBCLASS
            || function.prog_if != XHCI_PROG_IF
        {
            return;
        }
        if let Some(bar) = crate::arch::pci::bar_info(function.bus, function.device, function.function, 0) {
            if bar.kind == crate::arch::pci::PciBarKind::Memory {
                found = Some((function.bus, function.device, function.function, bar.base));
            }
        }
    });

    let Some((bus, device, function, mmio_base)) = found else {
        crate::kprintln!("[xHCI] No xHCI controller found.");
        return;
    };

    match XhciController::new(bus, device, function, mmio_base) {
        Ok(mut ctrl) => match ctrl.init() {
            Ok(()) => {
                // SAFETY: published once during boot before any reader; see
                // `xhci_controller`.
                unsafe {
                    XHCI = Some(ctrl);
                }
                crate::kprintln!("[xHCI] Controller initialized.");
            }
            Err(error) => {
                crate::kprintln!("[xHCI] Initialization failed: {}", error);
                crate::kprintln!("XHCI_FAIL");
            }
        },
        Err(error) => {
            crate::kprintln!("[xHCI] Failed to create controller: {}", error);
            crate::kprintln!("XHCI_FAIL");
        }
    }
}