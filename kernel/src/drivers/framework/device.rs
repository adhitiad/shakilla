// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Device identity, resources and lifecycle states of the driver framework.

/// Maximum resources a single device can carry.
pub const MAX_RESOURCES: usize = 8;

/// Bus a device was discovered on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bus {
    Pci,
    Platform,
}

/// PCI location of one function.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PciAddress {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

impl PciAddress {
    /// Architecture-level location used by PCI/MSI helpers.
    pub fn location(self) -> crate::arch::pci::PciLocation {
        crate::arch::pci::PciLocation {
            bus: self.bus,
            device: self.device,
            function: self.function,
        }
    }
}

/// Stable identity of a discovered device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DeviceId {
    pub bus: Bus,
    pub pci: Option<PciAddress>,
    pub vendor: u16,
    pub device: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
}

/// Unique registry key: the PCI address or the platform device name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceKey {
    Pci(PciAddress),
    Platform(&'static str),
}

impl core::fmt::Display for DeviceKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Pci(address) => write!(
                f,
                "pci:{:02x}:{:02x}.{}",
                address.bus, address.device, address.function
            ),
            Self::Platform(name) => write!(f, "platform:{}", name),
        }
    }
}

/// Driver matching rule. A driver states exactly what it can bind to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Match {
    Any,
    PciClass {
        class: u8,
        subclass: u8,
        prog_if: Option<u8>,
    },
    PciId {
        vendor: u16,
        device: u16,
    },
    Platform(&'static str),
}

/// Hardware resource handed to exactly one bound driver.
///
/// `Mmio` and `IoPort` describe register windows identified by their PCI BAR
/// index (0 for platform devices), `Irq` a legacy interrupt line, and `Dma`
/// the widest physical address the device can master. `MappedMemory` is a
/// firmware-provided window that is already mapped into the kernel address
/// space, so its address is a virtual address.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resource {
    Mmio { bar: u8, base: u64, len: u64 },
    IoPort { bar: u8, base: u16, len: u16 },
    Irq(u8),
    Dma { max_addr: u64 },
    MappedMemory { addr: u64, len: u64 },
}

/// Lifecycle state of one device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceState {
    /// Found on a bus, no driver bound yet.
    Discovered,
    /// A driver matched; probe has not run.
    Matched,
    /// Probe succeeded; the device is not yet started.
    Probed,
    /// Driver started; the device is owned by that driver.
    Started,
    /// Started device quiesced for sleep.
    Suspended,
    /// Driver stopped; hardware released.
    Stopped,
    /// Probe, start, suspend or resume failed.
    Failed,
    /// Device removed from the registry.
    Removed,
}

impl DeviceState {
    /// Whether the lifecycle may move from `self` to `next`.
    ///
    /// Illegal transitions are rejected by the registry, so a driver can
    /// never be suspended before it started or resumed after removal.
    pub fn can_transition(self, next: Self) -> bool {
        use DeviceState::*;
        matches!(
            (self, next),
            (Discovered, Matched)
                | (Discovered, Removed)
                | (Matched, Probed)
                | (Matched, Failed)
                | (Matched, Removed)
                | (Probed, Started)
                | (Probed, Failed)
                | (Probed, Removed)
                | (Started, Suspended)
                | (Started, Stopped)
                | (Started, Failed)
                | (Started, Removed)
                | (Suspended, Started)
                | (Suspended, Failed)
                | (Suspended, Removed)
                | (Stopped, Matched)
                | (Stopped, Removed)
                | (Failed, Matched)
                | (Failed, Removed)
        )
    }
}

/// One discovered device: identity plus the resources it owns.
#[derive(Clone, Copy)]
pub struct Device {
    pub id: DeviceId,
    /// Human-readable class name (`"vga-text"`, `"pci"`, ...).
    pub name: &'static str,
    resources: [Option<Resource>; MAX_RESOURCES],
    resource_count: usize,
}

impl Device {
    /// A platform (non-PCI) device such as the PS/2 controller or VGA.
    pub const fn platform(name: &'static str) -> Self {
        Self {
            id: DeviceId {
                bus: Bus::Platform,
                pci: None,
                vendor: 0,
                device: 0,
                class: 0,
                subclass: 0,
                prog_if: 0,
            },
            name,
            resources: [None; MAX_RESOURCES],
            resource_count: 0,
        }
    }

    /// A PCI function.
    pub const fn pci(
        address: PciAddress,
        vendor: u16,
        device: u16,
        class: u8,
        subclass: u8,
        prog_if: u8,
    ) -> Self {
        Self {
            id: DeviceId {
                bus: Bus::Pci,
                pci: Some(address),
                vendor,
                device,
                class,
                subclass,
                prog_if,
            },
            name: "pci",
            resources: [None; MAX_RESOURCES],
            resource_count: 0,
        }
    }

    /// Attach one resource (up to [`MAX_RESOURCES`]; extras are dropped).
    pub fn with_resource(mut self, resource: Resource) -> Self {
        if self.resource_count < MAX_RESOURCES {
            self.resources[self.resource_count] = Some(resource);
            self.resource_count += 1;
        }
        self
    }

    /// Registry key of this device.
    pub fn key(&self) -> DeviceKey {
        match self.id.pci {
            Some(address) => DeviceKey::Pci(address),
            None => DeviceKey::Platform(self.name),
        }
    }

    /// Iterate the resources of this device.
    pub fn resources(&self) -> impl Iterator<Item = Resource> + '_ {
        self.resources[..self.resource_count]
            .iter()
            .flatten()
            .copied()
    }

    pub fn has_io_port(&self, base: u16) -> bool {
        self.resources()
            .any(|resource| matches!(resource, Resource::IoPort { base: b, .. } if b == base))
    }

    pub fn has_mmio(&self, base: u64) -> bool {
        self.resources()
            .any(|resource| matches!(resource, Resource::Mmio { base: b, .. } if b == base))
    }

    /// Base and length of the MMIO window at PCI BAR `bar`.
    pub fn mmio_bar(&self, bar: u8) -> Option<(u64, u64)> {
        self.resources().find_map(|resource| match resource {
            Resource::Mmio { bar: b, base, len } if b == bar => Some((base, len)),
            _ => None,
        })
    }

    /// Base and length of the I/O port window at PCI BAR `bar`.
    pub fn io_port_bar(&self, bar: u8) -> Option<(u16, u16)> {
        self.resources().find_map(|resource| match resource {
            Resource::IoPort { bar: b, base, len } if b == bar => Some((base, len)),
            _ => None,
        })
    }

    pub fn has_irq(&self, irq: u8) -> bool {
        self.resources().any(|resource| resource == Resource::Irq(irq))
    }

    /// Narrowest DMA address limit the device declared, if any. DMA buffers
    /// for this device must be allocated below it.
    pub fn dma_limit(&self) -> Option<u64> {
        self.resources()
            .filter_map(|resource| match resource {
                Resource::Dma { max_addr } => Some(max_addr),
                _ => None,
            })
            .min()
    }

    /// Already-mapped firmware memory window (framebuffer): virtual address
    /// and length.
    pub fn mapped_memory(&self) -> Option<(u64, u64)> {
        self.resources().find_map(|resource| match resource {
            Resource::MappedMemory { addr, len } => Some((addr, len)),
            _ => None,
        })
    }

    /// Check this device against a matching rule.
    pub fn matches(&self, spec: &Match) -> bool {
        match *spec {
            Match::Any => true,
            Match::PciClass {
                class,
                subclass,
                prog_if,
            } => {
                self.id.bus == Bus::Pci
                    && self.id.class == class
                    && self.id.subclass == subclass
                    && match prog_if {
                        Some(wanted) => self.id.prog_if == wanted,
                        None => true,
                    }
            }
            Match::PciId { vendor, device } => {
                self.id.bus == Bus::Pci && self.id.vendor == vendor && self.id.device == device
            }
            Match::Platform(name) => self.id.bus == Bus::Platform && self.name == name,
        }
    }
}
