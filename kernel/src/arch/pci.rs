//! PCI bus enumeration and configuration space access.
//!
//! Uses PCI Configuration Mechanism #1:
//!   CONFIG_ADDR port = 0xCF8 (32-bit write)
//!   CONFIG_DATA port = 0xCFC (32-bit read/write)
//!
//! To access a register, write:
//!   0x80000000 | (bus << 16) | (device << 11) | (function << 8) | (offset & 0xFC)
//! to CONFIG_ADDR, then read/write CONFIG_DATA.

use crate::arch::{inl, outl};

const PCI_CONFIG_ADDR: u16 = 0xCF8;
const PCI_CONFIG_DATA: u16 = 0xCFC;

pub const PCI_REG_VENDOR_ID: u16 = 0x00;
pub const PCI_REG_DEVICE_ID: u16 = 0x02;
pub const PCI_REG_COMMAND: u16 = 0x04;
pub const PCI_REG_STATUS: u16 = 0x06;
pub const PCI_REG_PROG_IF: u16 = 0x09;
pub const PCI_REG_SUBCLASS: u16 = 0x0A;
pub const PCI_REG_BASE_CLASS: u16 = 0x0B;
pub const PCI_REG_HEADER_TYPE: u16 = 0x0E;
pub const PCI_REG_BAR0: u16 = 0x10;
pub const PCI_REG_CAP_POINTER: u16 = 0x34;
pub const PCI_REG_INTERRUPT_LINE: u16 = 0x3C;
pub const PCI_REG_INTERRUPT_PIN: u16 = 0x3D;

pub const PCI_STATUS_CAP_LIST: u16 = 0x0010;
pub const PCI_CAP_ID_MSI: u8 = 0x05;
pub const PCI_CAP_ID_MSIX: u8 = 0x11;

pub const PCI_COMMAND_MEMORY_SPACE: u16 = 0x0002;
pub const PCI_COMMAND_IO_SPACE: u16 = 0x0001;
pub const PCI_COMMAND_BUS_MASTER: u16 = 0x0004;pub const HEADER_TYPE_MULTIFUNC: u8 = 0x80;

/// One PCI function found by enumeration.
#[derive(Clone, Copy)]
pub struct PciFunction {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub base_class: u8,
    pub sub_class: u8,
    pub prog_if: u8,
    pub header_type: u8,
}

/// PCI function location used by register-access helpers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PciLocation {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

/// BAR address space kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PciBarKind {
    Memory,
    Io,
}

/// One decoded base address register.
#[derive(Clone, Copy)]
pub struct PciBar {
    pub kind: PciBarKind,
    pub base: u64,
    pub len: u64,
    /// True for the lower half of a 64-bit memory BAR; the next BAR index is
    /// the upper half and must not be decoded separately.
    pub is_64bit: bool,
}

/// MSI capability summary of one function.
#[derive(Clone, Copy)]
pub struct MsiCapability {
    /// Capability offset in configuration space.
    pub offset: u8,
    /// Number of vectors the function can signal (1 << MMC).
    pub vectors: u16,
    pub enabled: bool,
    pub is_64bit: bool,
    pub per_vector_mask: bool,
}

/// MSI-X capability summary of one function.
#[derive(Clone, Copy)]
pub struct MsixCapability {
    /// Capability offset in configuration space.
    pub offset: u8,
    /// Table size in entries.
    pub vectors: u16,
    pub enabled: bool,
    /// BAR indicator holding the MSI-X table.
    pub table_bar: u8,
    /// Byte offset of the table inside that BAR.
    pub table_offset: u32,
}

/// Interrupt capabilities discovered in the PCI capability list.
#[derive(Clone, Copy, Default)]
pub struct InterruptCapabilities {
    pub msi: Option<MsiCapability>,
    pub msix: Option<MsixCapability>,
}

impl InterruptCapabilities {
    pub fn any(&self) -> bool {
        self.msi.is_some() || self.msix.is_some()
    }
}

#[repr(u16)]
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum PciBaseClass {
    Unclassified = 0x00,
    MassStorageController = 0x01,
    NetworkController = 0x02,
    DisplayController = 0x03,
    MultimediaController = 0x04,
    MemoryController = 0x05,
    BridgeDevice = 0x06,
    SimpleCommunicationController = 0x07,
    BaseSystemPeripheral = 0x08,
    InputDeviceController = 0x09,
    DockingStation = 0x0A,
    Processor = 0x0B,
    SerialBusController = 0x0C,
    WirelessController = 0x0D,
    IntelligentIOController = 0x0E,
    SatelliteCommunicationController = 0x0F,
    EncryptionController = 0x10,
    SignalProcessingController = 0x11,
    ProcessingAccelerator = 0x12,
    NonEssentialInstrumentation = 0x13,
    Coprocessor = 0x40,
    UnassignedClass = 0xFF,
}

/// Read a 32-bit value from PCI configuration space.
pub(crate) fn pci_read_dword(bus: u8, device: u8, function: u8, offset: u16) -> u32 {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(PCI_CONFIG_ADDR, address);
        inl(PCI_CONFIG_DATA)
    }
}

/// Write a 32-bit value to PCI configuration space.
pub(crate) fn pci_write_dword(bus: u8, device: u8, function: u8, offset: u16, value: u32) {
    let address: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(PCI_CONFIG_ADDR, address);
        outl(PCI_CONFIG_DATA, value);
    }
}

/// Read a 16-bit value from PCI configuration space.
pub(crate) fn pci_read_word(bus: u8, device: u8, function: u8, offset: u16) -> u16 {
    let value = pci_read_dword(bus, device, function, offset & !0x02);
    if offset & 0x02 != 0 {
        (value >> 16) as u16
    } else {
        value as u16
    }
}

/// Write a 16-bit value to PCI configuration space.
pub(crate) fn pci_write_word(bus: u8, device: u8, function: u8, offset: u16, value: u16) {
    let current = pci_read_dword(bus, device, function, offset & !0x02);
    let new_value = if offset & 0x02 != 0 {
        (current & 0x0000FFFF) | ((value as u32) << 16)
    } else {
        (current & 0xFFFF0000) | (value as u32)
    };
    pci_write_dword(bus, device, function, offset & !0x02, new_value);
}

/// Read an 8-bit value from PCI configuration space.
pub(crate) fn pci_read_byte(bus: u8, device: u8, function: u8, offset: u16) -> u8 {
    let value = pci_read_dword(bus, device, function, offset & !0x03);
    let shift = (offset & 0x03) * 8;
    (value >> shift) as u8
}

/// Enable bus mastering and memory space access for a PCI device.
fn pci_enable_bus_master(bus: u8, device: u8, function: u8) {
    let command = pci_read_word(bus, device, function, PCI_REG_COMMAND);
    let new_command = command | PCI_COMMAND_MEMORY_SPACE | PCI_COMMAND_BUS_MASTER;
    if new_command != command {
        pci_write_word(bus, device, function, PCI_REG_COMMAND, new_command);
    }
}

/// Visit every present PCI function (function 0 always, further functions of
/// multifunction devices).
pub fn for_each_function(mut visit: impl FnMut(PciFunction)) {
    for bus in 0u8..=255 {
        for device in 0..32u8 {
            let vendor_id = pci_read_word(bus, device, 0, PCI_REG_VENDOR_ID);
            if vendor_id == 0xFFFF {
                continue;
            }
            let header_type = pci_read_byte(bus, device, 0, PCI_REG_HEADER_TYPE);
            let functions = if header_type & HEADER_TYPE_MULTIFUNC != 0 {
                8
            } else {
                1
            };
            for function in 0..functions {
                let vendor_id = pci_read_word(bus, device, function, PCI_REG_VENDOR_ID);
                if vendor_id == 0xFFFF {
                    continue;
                }
                visit(PciFunction {
                    bus,
                    device,
                    function,
                    vendor_id,
                    device_id: pci_read_word(bus, device, function, PCI_REG_DEVICE_ID),
                    base_class: pci_read_byte(bus, device, function, PCI_REG_BASE_CLASS),
                    sub_class: pci_read_byte(bus, device, function, PCI_REG_SUBCLASS),
                    prog_if: pci_read_byte(bus, device, function, PCI_REG_PROG_IF),
                    header_type,
                });
            }
        }
    }
}

/// Decode and size one base address register.
///
/// Sizing follows the PCI specification: the BAR is written with all ones
/// while the device's address decoding is disabled in the command register,
/// the read-back mask gives the length, and the original value and command
/// word are restored before returning. Devices that implement no BAR at this
/// index read back zero and yield `None`.
pub fn bar_info(bus: u8, device: u8, function: u8, index: u8) -> Option<PciBar> {
    if index >= 6 {
        return None;
    }
    let offset = PCI_REG_BAR0 + index as u16 * 4;
    let raw = pci_read_dword(bus, device, function, offset);
    if raw == 0 || raw == 0xFFFF_FFFF {
        return None;
    }

    // Disable I/O and memory decoding while probing so the all-ones write is
    // never acted upon by the device.
    let command = pci_read_word(bus, device, function, PCI_REG_COMMAND);
    pci_write_word(
        bus,
        device,
        function,
        PCI_REG_COMMAND,
        command & !(PCI_COMMAND_IO_SPACE | PCI_COMMAND_MEMORY_SPACE),
    );

    let (kind, base, len, is_64bit) = if raw & 0x1 != 0 {
        pci_write_dword(bus, device, function, offset, 0xFFFF_FFFF);
        let mask = pci_read_dword(bus, device, function, offset);
        pci_write_dword(bus, device, function, offset, raw);
        let len = (!(mask & !0x3)).wrapping_add(1) & 0xFFFF;
        (PciBarKind::Io, (raw & !0x3) as u64, len as u64, false)
    } else {
        let is_64bit = raw & 0x6 == 0x4;
        let (high_raw, high_mask) = if is_64bit && index < 5 {
            let high_offset = offset + 4;
            let high_raw = pci_read_dword(bus, device, function, high_offset);
            pci_write_dword(bus, device, function, high_offset, 0xFFFF_FFFF);
            let high_mask = pci_read_dword(bus, device, function, high_offset);
            pci_write_dword(bus, device, function, high_offset, high_raw);
            (high_raw as u64, high_mask as u64)
        } else {
            (0, 0)
        };
        pci_write_dword(bus, device, function, offset, 0xFFFF_FFFF);
        let mask = pci_read_dword(bus, device, function, offset);
        pci_write_dword(bus, device, function, offset, raw);
        let base = ((raw & !0xF) as u64) | (high_raw << 32);
        let full_mask = ((mask & !0xF) as u64) | (high_mask << 32);
        // A 32-bit BAR must be complemented in 32 bits, otherwise the upper
        // half of the u64 becomes all ones and inflates the length.
        let len = if is_64bit {
            (!full_mask).wrapping_add(1)
        } else {
            ((!(full_mask as u32)).wrapping_add(1)) as u64
        };
        (PciBarKind::Memory, base, len, is_64bit)
    };

    pci_write_word(bus, device, function, PCI_REG_COMMAND, command);

    if base == 0 || len == 0 {
        return None;
    }
    Some(PciBar {
        kind,
        base,
        len,
        is_64bit,
    })
}

/// Walk the PCI capability list and summarize MSI/MSI-X support.
///
/// The capability list exists only when the status register advertises it;
/// the walk is bounded and stops at the list terminator. This reports
/// capabilities; it does not enable or deliver MSI/MSI-X.
pub fn interrupt_capabilities(
    bus: u8,
    device: u8,
    function: u8,
) -> InterruptCapabilities {
    let mut capabilities = InterruptCapabilities::default();
    let status = pci_read_word(bus, device, function, PCI_REG_STATUS);
    if status & PCI_STATUS_CAP_LIST == 0 {
        return capabilities;
    }
    let mut pointer = pci_read_byte(bus, device, function, PCI_REG_CAP_POINTER) & !0x3;
    // A malformed list must not loop forever; PCI lists have few entries.
    for _ in 0..48 {
        if pointer < 0x40 {
            break;
        }
        let offset = pointer as u16;
        let id = pci_read_byte(bus, device, function, offset);
        let next = pci_read_byte(bus, device, function, offset + 1) & !0x3;
        match id {
            PCI_CAP_ID_MSI if capabilities.msi.is_none() => {
                let control = pci_read_word(bus, device, function, offset + 2);
                capabilities.msi = Some(MsiCapability {
                    offset: pointer,
                    vectors: 1 << ((control >> 1) & 0x7),
                    enabled: control & 1 != 0,
                    is_64bit: control & (1 << 7) != 0,
                    per_vector_mask: control & (1 << 8) != 0,
                });
            }
            PCI_CAP_ID_MSIX if capabilities.msix.is_none() => {
                let control = pci_read_word(bus, device, function, offset + 2);
                let table = pci_read_dword(bus, device, function, offset + 4);
                capabilities.msix = Some(MsixCapability {
                    offset: pointer,
                    vectors: (control & 0x7FF) + 1,
                    enabled: control & (1 << 15) != 0,
                    table_bar: (table & 0x7) as u8,
                    table_offset: table & !0x7,
                });
            }
            _ => {}
        }
        pointer = next;
    }
    capabilities
}

/// Legacy interrupt line assigned by firmware (0xFF or 0 means unassigned).
pub fn interrupt_line(bus: u8, device: u8, function: u8) -> u8 {
    pci_read_byte(bus, device, function, PCI_REG_INTERRUPT_LINE)
}

/// Legacy interrupt pin (0 = none, 1 = INTA ... 4 = INTD).
pub fn interrupt_pin(bus: u8, device: u8, function: u8) -> u8 {
    pci_read_byte(bus, device, function, PCI_REG_INTERRUPT_PIN)
}

/// Log every PCI function that supports MSI and/or MSI-X.
///
/// Discovery only: vector allocation and delivery are part of the APIC
/// interrupt infrastructure, not the driver framework.
pub fn log_interrupt_capabilities() {
    for_each_function(|function| {
        let capabilities =
            interrupt_capabilities(function.bus, function.device, function.function);
        if !capabilities.any() {
            return;
        }
        match (capabilities.msi, capabilities.msix) {
            (Some(msi), Some(msix)) => crate::kprintln!(
                "[PCI] {:02x}:{:02x}.{} msi cap={:#x} vectors={} enabled={} pvm={} | msix cap={:#x} vectors={} enabled={} table=bar{}+{:#x}",
                function.bus, function.device, function.function,
                msi.offset, msi.vectors, msi.enabled, msi.per_vector_mask,
                msix.offset, msix.vectors, msix.enabled, msix.table_bar, msix.table_offset
            ),
            (Some(msi), None) => crate::kprintln!(
                "[PCI] {:02x}:{:02x}.{} msi cap={:#x} vectors={} enabled={} 64bit={} pvm={}",
                function.bus, function.device, function.function,
                msi.offset, msi.vectors, msi.enabled, msi.is_64bit, msi.per_vector_mask
            ),
            (None, Some(msix)) => crate::kprintln!(
                "[PCI] {:02x}:{:02x}.{} msix cap={:#x} vectors={} enabled={} table=bar{}+{:#x}",
                function.bus, function.device, function.function,
                msix.offset, msix.vectors, msix.enabled, msix.table_bar, msix.table_offset
            ),
            (None, None) => {}
        }
    });
}

/// Log every PCI function and its decoded BARs, then enable bus mastering.
pub fn pci_enumerate_bus() {
    for_each_function(|function| {
        crate::kprintln!(
            "[PCI] bus={} dev={} func={} vendor={:#06x} device={:#06x} \
             class={:#04x} subclass={:#04x} prog={:#04x}",
            function.bus,
            function.device,
            function.function,
            function.vendor_id,
            function.device_id,
            function.base_class,
            function.sub_class,
            function.prog_if
        );
        // BARs are only decoded for normal (header type 0) functions; bridges
        // use a different layout and must not be probed.
        let mut index = 0u8;
        while index < 6 && function.header_type & 0x7F == 0 {
            if let Some(bar) = bar_info(function.bus, function.device, function.function, index) {
                match bar.kind {
                    PciBarKind::Memory => crate::kprintln!(
                        "[PCI]   BAR{} mmio {:#x}+{:#x}",
                        index,
                        bar.base,
                        bar.len
                    ),
                    PciBarKind::Io => crate::kprintln!(
                        "[PCI]   BAR{} io   {:#x}+{:#x}",
                        index,
                        bar.base,
                        bar.len
                    ),
                }
                if bar.is_64bit {
                    index += 1;
                }
            }
            index += 1;
        }
        pci_enable_bus_master(function.bus, function.device, function.function);
    });
}

/// Initialize PCI subsystem: enumerate bus and enable bus mastering.
pub fn pci_init() {
    crate::kprintln!("[PCI] Starting PCI enumeration...");
    pci_enumerate_bus();
    log_interrupt_capabilities();
    crate::kprintln!("[PCI] Enumeration complete.");
}
