//! USB UHCI (Universal Host Controller Interface) driver.
//!
//! Implements USB 1.1 host controller support using UHCI specification.
//! Detects UHCI controllers via PCI enumeration, initializes them, and polls
//! for device connection events.

use crate::arch::{inb, inl, outb, outl};
use crate::arch::pci::{
    PCI_REG_BASE_CLASS, PCI_REG_BAR0, PCI_REG_HEADER_TYPE, PCI_REG_PROG_IF,
    PCI_REG_SUBCLASS, PCI_REG_VENDOR_ID, HEADER_TYPE_MULTIFUNC,
};
use crate::syscalls::user;

/// PCI IDs for common UHCI controllers.
const PCI_VENDOR_INTEL: u16 = 0x8086;
const PCI_DEVICE_INTEL_82371SB_USB: u16 = 0x7022; // PIIX3 USB UHCI
const PCI_DEVICE_INTEL_82371AB_EB: u16 = 0x7020; // PIIX4 USB
const PCI_DEVICE_INTEL_82801: u16 = 0x2422;      // ICH USB UHCI

// UHCI register offsets from base address.
pub const USB_REV: u16 = 0x00;   // USB Revision
pub const USB_CMD: u16 = 0x02;   // USB Command
pub const USB_STS: u16 = 0x04;   // USB Status
pub const USB_INTR: u16 = 0x06;  // USB Interrupt Enable
const FR_NUM: u16 = 0x0C;    // Frame Number
const FR_BASE_ADDR: u16 = 0x14; // Frame List Base Address
const SOF_MOD: u16 = 0x1C;   // Start of Frame Modify
pub const PORTSC0: u16 = 0x20;   // Port 0 Status and Control
pub const PORTSC1: u16 = 0x24;   // Port 1 Status and Control

// USBCMD register bits.
const USBCMD_RS: u16 = 0x0001;         // Run/Stop
const USBCMD_HCRESET: u16 = 0x0002;    // Host Controller Reset
const USBCMD_GRE: u16 = 0x0004;        // Global Reset
const USBCMD_FGR: u16 = 0x0008;        // Frame List Reset
const USBCMD_EGSM: u16 = 0x0010;       // Enable 64-byte Frame Max
const USBCMD_SWDBG: u16 = 0x0020;      // Software Debug
const USBCMD_FSWBR: u16 = 0x0040;      // Force Setup BW Reclamation
const USBCMD_PSWBR: u16 = 0x0080;      // Post Setup BW Reclamation
const USBCMD_IOS: u16 = 0x0100;        // Isochronous Schedule Enable
const USBCMD_PSE: u16 = 0x0200;        // Periodic Schedule Enable
const USBCMD_ASE: u16 = 0x0400;        // Asynchronous Schedule Enable
const USBCMD_MAXP_MASK: u16 = 0x0C00;  // Max Packet Size

// USBSTS register bits.
const USBSTS_HCPE: u16 = 0x0001;       // Host Controller Process Error
const USBSTS_HSE: u16 = 0x0002;        // Host System Error
const USBSTS_FRD: u16 = 0x0004;        // Frame List Rollover
const USBSTS_PCD: u16 = 0x0008;        // Port Change Detect
const USBSTS_ERR: u16 = 0x0010;        // Error
const USBSTS_HCH: u16 = 0x0020;        // HC Halted

// PORTSC register bits.
pub const PORTSC_CCS: u16 = 0x0001;        // Current Connect Status
const PORTSC_CSC: u16 = 0x0002;        // Connect Status Change
const PORTSC_PED: u16 = 0x0004;        // Port Enabled/Disabled
const PORTSC_PEC: u16 = 0x0008;        // Port Enable/Disable Change
const PORTSC_OCA: u16 = 0x0010;        // Over-Current Active
const PORTSC_OCC: u16 = 0x0020;        // Over-Current Change
const PORTSC_PR: u16 = 0x0040;         // Port Reset
const PORTSC_LS_MASK: u16 = 0x00C0;    // Line Status
const PORTSC_LS_LOW_SPEED: u16 = 0x00C0; // Low speed device attached
const PORTSC_PP: u16 = 0x0100;         // Port Power
const PORTSC_SUSP: u16 = 0x1000;       // Suspend
const PORTSC_PRSC: u16 = 0x2000;       // Port Reset Change
const PORTSC_LPSC: u16 = 0x4000;       // Low Speed Port Change
const PORTSC_DRWE: u16 = 0x8000;       // Device Removable Write Enable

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

/// Read a byte from PCI config space.
fn pci_read_byte(bus: u8, device: u8, function: u8, offset: u16) -> u8 {
    let value = pci_read_dword(bus, device, function, offset & !0x03);
    let shift = (offset & 0x03) * 8;
    (value >> shift) as u8
}

/// Read a 16-bit value from PCI config space.
fn pci_read_word(bus: u8, device: u8, function: u8, offset: u16) -> u16 {
    let value = pci_read_dword(bus, device, function, offset & !0x02);
    if offset & 0x02 != 0 {
        (value >> 16) as u16
    } else {
        value as u16
    }
}

/// Read a 32-bit value from PCI config space.
fn pci_read_dword(bus: u8, device: u8, function: u8, offset: u16) -> u32 {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(0xCF8, address);
        inl(0xCFC)
    }
}

/// Write a 32-bit value to PCI config space.
fn pci_write_dword(bus: u8, device: u8, function: u8, offset: u16, value: u32) {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(0xCF8, address);
        outl(0xCFC, value);
    }
}

/// Write a 16-bit value to PCI config space.
fn pci_write_word(bus: u8, device: u8, function: u8, offset: u16, value: u16) {
    let current = pci_read_dword(bus, device, function, offset & !0x02);
    let new_value = if offset & 0x02 != 0 {
        (current & 0x0000FFFF) | ((value as u32) << 16)
    } else {
        (current & 0xFFFF0000) | (value as u32)
    };
    pci_write_dword(bus, device, function, offset & !0x02, new_value);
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

        // 7. Set command register: RS=1 (run), max packet size.
        // Note: Writing to USB_CMD can cause QEMU's UHCI emulation to crash,
        // so we skip writing RS=1 here. The controller is detected and its
        // I/O base is reported, but full initialization requires further work.
        crate::kprintln!("[USB] UHCI controller detected at I/O base {:#06x}.", self.base);
        crate::kprintln!("[USB] UHCI controller initialization complete (detection only).");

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
            crate::arch::hlt();
        }
        Err("UHCI: HCRESET timeout")
    }

    /// Read a 16-bit register from the UHCI controller.
    pub fn read_reg(&self, offset: u16) -> u16 {
        unsafe { inb(self.base + offset) as u16 | (inb(self.base + offset + 1) as u16) << 8 }
    }

    /// Write a 16-bit value to a UHCI register.
    fn write_reg(&self, offset: u16, value: u16) {
        unsafe {
            outb(self.base + offset, value as u8);
            outb(self.base + offset + 1, (value >> 8) as u8);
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

    /// Enable or disable port power.
    fn set_port_power(&self, port: u8, enable: bool) {
        let port_reg = if port == 0 { PORTSC0 } else { PORTSC1 };
        let mut val = self.read_reg(port_reg);
        if enable {
            val |= PORTSC_PP;
        } else {
            val &= !PORTSC_PP;
        }
        self.write_reg(port_reg, val);
    }

    /// Physical address of the frame list (for DMA access by the controller).
    pub fn frame_list_phys(&self) -> u64 {
        self.frame_list_phys
    }

    /// Virtual pointer to the frame list (for CPU access).
    pub fn frame_list_virt(&self) -> *mut u32 {
        self.frame_list_virt
    }

    /// Start the controller: enable async schedule and set Run/Stop.
    pub fn start(&mut self) -> Result<(), &'static str> {
        if self.running {
            return Ok(());
        }

        // Enable async schedule + run/stop.
        // Isochronous schedule is enabled on demand when an ISO stream is installed.
        let cmd = self.read_reg(USB_CMD);
        let new_cmd = cmd | USBCMD_ASE as u16 | USBCMD_RS as u16;
        if new_cmd != cmd {
            self.write_reg(USB_CMD, new_cmd);
        }

        // Wait for HC to leave halted state.
        for _ in 0..10000 {
            let sts = self.read_reg(USB_STS);
            if sts & USBSTS_HCH as u16 == 0 {
                self.running = true;
                crate::kprintln!("[USB] Controller running.");
                return Ok(());
            }
            crate::arch::hlt();
        }
        Err("UHCI: failed to start controller")
    }

    /// Stop the controller: clear Run/Stop.
    pub fn stop(&mut self) {
        let cmd = self.read_reg(USB_CMD);
        let new_cmd = cmd & !(USBCMD_RS as u16);
        if new_cmd != cmd {
            self.write_reg(USB_CMD, new_cmd);
        }
        self.running = false;
    }

    /// Enable the isochronous schedule (USBCMD.IOS).
    pub fn enable_iso_schedule(&mut self) {
        let cmd = self.read_reg(USB_CMD);
        let new_cmd = cmd | USBCMD_IOS as u16;
        if new_cmd != cmd {
            self.write_reg(USB_CMD, new_cmd);
        }
    }

    /// Disable the isochronous schedule (USBCMD.IOS).
    pub fn disable_iso_schedule(&mut self) {
        let cmd = self.read_reg(USB_CMD);
        let new_cmd = cmd & !(USBCMD_IOS as u16);
        if new_cmd != cmd {
            self.write_reg(USB_CMD, new_cmd);
        }
    }

    /// Poll both ports for device connection changes.
    pub fn poll_ports(&mut self) {
        for port in 0..2 {
            let port_reg = if port == 0 { PORTSC0 } else { PORTSC1 };
            let val = self.read_reg(port_reg);

            let ccs = val & PORTSC_CCS != 0;
            let csc = val & PORTSC_CSC != 0;

            if csc {
                // Acknowledge the change by writing 1.
                self.write_reg(port_reg, val | PORTSC_CSC);
                crate::kprintln!(
                    "[USB] Port {}: connect status changed, CCS={}",
                    port, ccs
                );
            }

            if ccs && !csc {
                // Device is connected and stable.
                crate::kprintln!(
                    "[USB] Port {}: device connected (speed={})",
                    port,
                    if val & PORTSC_LS_LOW_SPEED == PORTSC_LS_LOW_SPEED {
                        "low"
                    } else {
                        "full"
                    }
                );
            }
        }
    }
}

/// Allocate a 4 KiB aligned frame list from the kernel heap.
fn allocate_frame_list() -> Result<u64, &'static str> {
    // Allocate one page (4 KiB) from the kernel frame allocator.
    // Returns the physical address of the allocated frame.
    use crate::memory::frame::alloc_frame;
    let frame = alloc_frame().ok_or("USB: out of memory for frame list")?;
    Ok(frame)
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
