//! USB UHCI (Universal Host Controller Interface) driver.
//!
//! Implements USB 1.1 host controller support using UHCI specification.
//! Detects UHCI controllers via PCI enumeration, initializes them, and polls
//! for device connection events.

#![allow(dead_code)] // Constants and functions for TASK-15 driver framework

use crate::arch::{inb, inw, outb, outl, outw};
use crate::arch::pci::{
    PCI_REG_BASE_CLASS, PCI_REG_BAR0, PCI_REG_HEADER_TYPE, PCI_REG_PROG_IF,
    PCI_REG_SUBCLASS, PCI_REG_VENDOR_ID, HEADER_TYPE_MULTIFUNC,
};
use crate::usb::uhci_pci::{pci_read_byte, pci_read_dword, pci_read_word, pci_write_word};

// UHCI register offsets from the I/O base (UHCI 1.1 §2.1).
// The I/O BAR is 0x20 bytes: 8 registers plus two 16-bit port registers.
pub const USB_CMD: u16 = 0x00;   // USB Command
pub const USB_STS: u16 = 0x02;   // USB Status
pub const USB_INTR: u16 = 0x04;  // USB Interrupt Enable
const FR_NUM: u16 = 0x06;        // Frame Number
const FR_BASE_ADDR: u16 = 0x08;  // Frame List Base Address
const SOF_MOD: u16 = 0x0C;       // Start of Frame Modify
pub const PORTSC0: u16 = 0x10;   // Port 0 Status and Control
pub const PORTSC1: u16 = 0x12;   // Port 1 Status and Control

// USBCMD register bits.
const USBCMD_RS: u16 = 0x0001;         // Run/Stop
const USBCMD_HCRESET: u16 = 0x0002;    // Host Controller Reset
const USBCMD_GRESET: u16 = 0x0004;     // Global Reset
const USBCMD_EGSM: u16 = 0x0008;       // Global Suspend Mode
const USBCMD_FGR: u16 = 0x0010;        // Force Global Resume
const USBCMD_SWDBG: u16 = 0x0020;      // Software Debug
const USBCMD_CF: u16 = 0x0040;         // Config Flag
const USBCMD_MAXP: u16 = 0x0080;       // Max Packet (0 = 32 bytes, 1 = 64)

// USBSTS register bits.
const USBSTS_USBINT: u16 = 0x0001;     // Interrupt due to IOC
const USBSTS_ERR: u16 = 0x0002;        // Interrupt due to error
const USBSTS_RD: u16 = 0x0004;         // Resume Detect
const USBSTS_HSE: u16 = 0x0008;        // Host System Error
const USBSTS_HCPE: u16 = 0x0010;       // Host Controller Process Error
const USBSTS_HCH: u16 = 0x0020;        // HC Halted

// PORTSC register bits.
pub const PORTSC_CCS: u16 = 0x0001;     // Current Connect Status
const PORTSC_CSC: u16 = 0x0002;     // Connect Status Change (RW1C)
const PORTSC_PE: u16 = 0x0004;      // Port Enabled
const PORTSC_PEC: u16 = 0x0008;     // Port Enable Change (RW1C)
const PORTSC_RD: u16 = 0x0040;      // Resume Detect
const PORTSC_LSDA: u16 = 0x0100;    // Low-Speed Device Attached
const PORTSC_PR: u16 = 0x0200;      // Port Reset
const PORTSC_OCC: u16 = 0x0800;     // Over-Current Change (RW1C)
const PORTSC_SUSP: u16 = 0x1000;    // Suspend

// Frame list size: 1024 entries (4096 bytes), 4 KiB aligned.
pub const FRAME_LIST_SIZE: usize = 1024;

/// One UHCI controller instance.
pub struct UhciController {
    base: u16,
    frame_list_phys: u64,
    frame_list_virt: *mut u32,
    running: bool,
}

/// Global UHCI controller instance (single host controller support for now).
static mut UHCI: Option<UhciController> = None;

/// Get a mutable reference to the UHCI controller if initialized.
pub fn uhci_controller() -> Option<&'static mut UhciController> {
    unsafe { UHCI.as_mut() }
}

/// Initialize the UHCI controller found during PCI enumeration.
pub fn uhci_init() {
    // Scan all PCI devices for UHCI controllers.
    // UHCI: Base class 0x0C (Serial Bus Controller), Subclass 0x03 (USB),
    // Prog IF 0x00 (UHCI).
    for bus in 0u8..=255 {
        for device in 0..32u8 {
            let vendor_id = pci_read_word(bus, device, 0, PCI_REG_VENDOR_ID);
            if vendor_id == 0xFFFF {
                continue;
            }
            let header_type = pci_read_byte(bus, device, 0, PCI_REG_HEADER_TYPE);
            let multifunction = header_type & HEADER_TYPE_MULTIFUNC != 0;

            for func in 0..8u8 {
                if !multifunction && func > 0 {
                    break;
                }
                let vendor_id = pci_read_word(bus, device, func, 0x00);
                if vendor_id == 0xFFFF {
                    continue;
                }
                let device_id = pci_read_word(bus, device, func, 0x02);
                let base_class = pci_read_byte(bus, device, func, PCI_REG_BASE_CLASS);
                let sub_class = pci_read_byte(bus, device, func, PCI_REG_SUBCLASS);
                let prog_if = pci_read_byte(bus, device, func, PCI_REG_PROG_IF);

                crate::kprintln!(
                    "[USB] Scanning bus={} dev={} func={} vendor={:#06x} device={:#06x} class={:#04x} subclass={:#04x} prog={:#04x}",
                    bus, device, func, vendor_id, device_id, base_class, sub_class, prog_if
                );

                if base_class == 0x0C && sub_class == 0x03 && prog_if == 0x00 {
                    crate::kprintln!(
                        "[USB] Found UHCI controller at bus={} dev={} func={} \
                         vendor={:#06x} device={:#06x}",
                        bus, device, func, vendor_id, device_id
                    );

                    // Read BARs to find I/O base address.
                    let mut io_base: u16 = 0;
                    for bar_index in 0..6 {
                        let bar_offset = PCI_REG_BAR0 + (bar_index as u16 * 4);
                        let bar = pci_read_dword(bus, device, func, bar_offset);
                        if bar & 0x0001 == 1 {
                            // I/O space BAR - mask off low bits to get address
                            io_base = (bar & 0xFFFFFFFC) as u16;
                            break;
                        }
                    }
                    crate::kprintln!(
                        "[USB] UHCI I/O base address: {:#06x}",
                        io_base
                    );

                    // Enable bus mastering and I/O space.
                    let mut cmd = pci_read_word(bus, device, func, 0x04);
                    cmd |= 0x0001 | 0x0004; // I/O space + Bus master
                    pci_write_word(bus, device, func, 0x04, cmd);

                    // Initialize the controller.
                    match UhciController::new(io_base) {
                        Ok(mut ctrl) => {
                            if ctrl.init().is_ok() {
                                unsafe {
                                    UHCI = Some(ctrl);
                                }
                                crate::kprintln!("[USB] UHCI controller initialized.");
                            } else {
                                crate::kprintln!("[USB] UHCI initialization failed.");
                            }
                        }
                        Err(e) => {
                            crate::kprintln!("[USB] Failed to create UHCI controller: {}", e);
                        }
                    }
                    return;
                }
            }
        }
    }
    crate::kprintln!("[USB] No UHCI controller found.");
}

impl UhciController {
    /// Create a new UHCI controller instance without initializing it.
    fn new(base: u16) -> Result<Self, &'static str> {
        // Allocate frame list from kernel heap (4 KiB aligned).
        let frame_list_phys = allocate_frame_list()?;
        let frame_list_virt = crate::memory::frame::phys_to_virt(frame_list_phys)
            as *mut u32;

        Ok(UhciController {
            base,
            frame_list_phys,
            frame_list_virt,
            running: false,
        })
    }

    /// Initialize the UHCI controller: reset, set up frame list, enable ports.
    fn init(&mut self) -> Result<(), &'static str> {
        // 1. Reset the host controller.
        self.reset_hc()?;

        // 2. Disable interrupts during init.
        self.write_reg(USB_INTR, 0x0000);

        // 3. Set frame list base address (bits 31:12, 4 KiB-aligned).
        self.write_reg32(FR_BASE_ADDR, (self.frame_list_phys as u32) & 0xFFFF_F000);

        // 4. Set SOF modify to default (0x40 = 1ms frame interval).
        self.write_reg(SOF_MOD, 0x0040);

        // 5. Clear status register.
        self.write_reg(USB_STS, 0xFFFF);

        // 6. Initialize frame list entries as terminated.
        // Bit 0 (T) must be set for empty entries; a zero entry is interpreted as
        // a valid TD pointer at address 0 and can make UHCI DMA-fetch garbage.
        crate::kprintln!("[USB] Clearing frame list...");
        for i in 0..FRAME_LIST_SIZE {
            unsafe {
                self.frame_list_virt.add(i).write(1u32); // T-bit = terminate
            }
        }
        crate::kprintln!("[USB] Frame list cleared.");

        // 7. The controller is started later: `start()` sets Run/Stop once the
        // frame list and transfer descriptors are ready.
        crate::kprintln!("[USB] UHCI controller detected at I/O base {:#06x}.", self.base);
        crate::kprintln!("[USB] UHCI controller initialization complete.");

        Ok(())
    }

    /// Reset the host controller.
    fn reset_hc(&mut self) -> Result<(), &'static str> {
        crate::kprintln!("[USB] Resetting HC...");
        self.write_reg(USB_CMD, USBCMD_HCRESET);
        // Wait for HCRESET to clear (hardware clears it when done).
        for _ in 0..10000 {
            let cmd = self.read_reg(USB_CMD);
            if cmd & USBCMD_HCRESET == 0 {
                crate::kprintln!("[USB] HCRESET cleared.");
                return Ok(());
            }
            crate::arch::pause();
        }
        Err("UHCI: HCRESET timeout")
    }

    /// Read a 16-bit register from the UHCI controller.
    pub fn read_reg(&self, offset: u16) -> u16 {
        unsafe { inw(self.base + offset) }
    }

    /// Write a 16-bit value to a UHCI register.
    fn write_reg(&self, offset: u16, value: u16) {
        unsafe {
            outw(self.base + offset, value);
        }
    }

    /// Write a 32-bit value to a UHCI register.
    fn write_reg32(&self, offset: u16, value: u32) {
        unsafe {
            outl(self.base + offset, value);
        }
    }

    /// Check if the controller is running (RS=1 and not halted).
    pub fn running(&self) -> bool {
        self.running
    }

    /// Physical address of the frame list (for DMA access by the controller).
    pub fn frame_list_phys(&self) -> u64 {
        self.frame_list_phys
    }

    /// Virtual pointer to the frame list (for CPU access).
    pub fn frame_list_virt(&self) -> *mut u32 {
        self.frame_list_virt
    }

    /// Start the controller: set Run/Stop.
    pub fn start(&mut self) -> Result<(), &'static str> {
        if self.running {
            return Ok(());
        }

        // UHCI runs the schedule directly from the frame list; RS is the only
        // enable bit (there are no separate periodic/async enable bits).
        let cmd = self.read_reg(USB_CMD);
        let new_cmd = cmd | USBCMD_RS;
        if new_cmd != cmd {
            self.write_reg(USB_CMD, new_cmd);
        }

        // Wait for HC to leave halted state.
        for _ in 0..10000 {
            let sts = self.read_reg(USB_STS);
            if sts & USBSTS_HCH == 0 {
                self.running = true;
                crate::kprintln!("[USB] Controller running.");
                return Ok(());
            }
            crate::arch::pause();
        }
        Err("UHCI: failed to start controller")
    }

    /// Stop the controller: clear Run/Stop.
    pub fn stop(&mut self) {
        let cmd = self.read_reg(USB_CMD);
        let new_cmd = cmd & !USBCMD_RS;
        if new_cmd != cmd {
            self.write_reg(USB_CMD, new_cmd);
        }
        self.running = false;
    }

    /// Reset one port and wait until the device is enabled.
    ///
    /// UHCI requires a port reset before any device on the port can be
    /// addressed; the port enable bit is set by the hardware afterwards.
    pub fn reset_port(&mut self, port: u8) -> Result<(), &'static str> {
        let port_reg = if port == 0 { PORTSC0 } else { PORTSC1 };
        let val = self.read_reg(port_reg);
        if val & PORTSC_CCS == 0 {
            return Err("USB: no device attached to port");
        }

        // Begin reset, preserving connect status.
        self.write_reg(port_reg, (val & !(PORTSC_CSC | PORTSC_PEC)) | PORTSC_PR);
        usb_delay_ms(50);

        // End reset, acknowledge change bits and enable the port. The UHCI
        // port enable bit is guest-writable and must be set after reset.
        let val = self.read_reg(port_reg);
        self.write_reg(
            port_reg,
            (val & !PORTSC_PR) | PORTSC_PE | PORTSC_CSC,
        );

        // Wait for the port to be enabled by the host controller.
        for _ in 0..100 {
            let val = self.read_reg(port_reg);
            if val & PORTSC_PE != 0 {
                self.write_reg(
                    port_reg,
                    (val & !(PORTSC_CSC | PORTSC_PEC)) | PORTSC_CSC | PORTSC_PEC,
                );
                return Ok(());
            }
            usb_delay_ms(1);
        }
        Err("USB: port reset timeout")
    }

    /// Poll both ports for device connection changes.
    pub fn poll_ports(&mut self) {
        for port in 0..2 {
            let port_reg = if port == 0 { PORTSC0 } else { PORTSC1 };
            let val = self.read_reg(port_reg);

            if val & PORTSC_CSC != 0 {
                // Acknowledge the change by writing 1 (RW1C).
                self.write_reg(port_reg, val | PORTSC_CSC);
                crate::kprintln!(
                    "[USB] Port {}: connect status changed, CCS={}",
                    port,
                    val & PORTSC_CCS != 0
                );
            }
        }
    }
}

/// Read the current 8254 channel-0 counter (latched, interrupt-free).
fn pit_counter() -> u16 {
    unsafe {
        outb(0x43, 0x00); // latch channel 0
        let lo = inb(0x40);
        let hi = inb(0x40);
        ((hi as u16) << 8) | lo as u16
    }
}

/// Wait for at least `ms` milliseconds using the 1.193182 MHz PIT counter.
///
/// Interrupt-independent: safe before the scheduler or interrupts are running.
pub(crate) fn usb_delay_ms(ms: u64) {
    const PIT_HZ: u64 = 1_193_182;
    let mut remaining = ms * PIT_HZ / 1000;
    let mut last = pit_counter();
    while remaining > 0 {
        let now = pit_counter();
        // The counter counts down and wraps at the reload value.
        let elapsed = last.wrapping_sub(now) as u64;
        remaining = remaining.saturating_sub(elapsed);
        last = now;
        crate::arch::pause();
    }
}

/// Physical address limit for UHCI DMA structures: the controller uses
/// 32-bit physical addresses (PCI bus-mastering).
pub(crate) const USB_DMA_LIMIT: u64 = 0x1_0000_0000;

/// Allocate one zeroed 4 KiB frame that the UHCI controller can address.
/// This is the DMA zone constraint of the frame allocator: on a machine with
/// memory above 4 GiB the general allocator could otherwise hand out an
/// unreachable frame.
pub(crate) fn alloc_dma_frame() -> Option<u64> {
    crate::memory::frame::alloc_frame_below(USB_DMA_LIMIT)
}

/// Allocate a 4 KiB aligned frame list from the kernel frame allocator.
fn allocate_frame_list() -> Result<u64, &'static str> {
    alloc_dma_frame().ok_or("USB: out of memory for frame list")
}

/// Initialize the USB subsystem (called from kernel_main).
pub fn usb_init() {
    crate::kprintln!("[USB] Initializing USB subsystem...");
    uhci_init();

    // Start the controller so it can process USB transactions and report
    // port connection status. Without RS=1, the UHCI controller will not
    // execute any schedule or report device connections.
    unsafe {
        if let Some(ref mut ctrl) = UHCI {
            if let Err(e) = ctrl.start() {
                crate::kprintln!("[USB] Failed to start controller: {}", e);
            }
        }
    }

    crate::kprintln!("[USB] USB initialization complete.");

    // Poll ports once after init.
    unsafe {
        if let Some(ref mut ctrl) = UHCI {
            ctrl.poll_ports();
        }
    }
}

/// Poll USB ports for device connection events.
pub fn usb_poll() {
    unsafe {
        if let Some(ref mut ctrl) = UHCI {
            ctrl.poll_ports();
        }
    }
}
