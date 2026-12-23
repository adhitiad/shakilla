// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! PCI discovery feeding the driver registry.

use super::device::{Device, PciAddress, Resource};
use super::registry::register_device;
use crate::arch::pci::{self, PciBarKind};

/// Enumerate every PCI function and register it as a device carrying its
/// decoded BAR resources. Returns the number of devices registered.
pub fn register_discovered() -> usize {
    let mut registered = 0;
    pci::for_each_function(|function| {
        let address = PciAddress {
            bus: function.bus,
            device: function.device,
            function: function.function,
        };
        let mut device = Device::pci(
            address,
            function.vendor_id,
            function.device_id,
            function.base_class,
            function.sub_class,
            function.prog_if,
        );
        let mut index = 0u8;
        while index < 6 && function.header_type & 0x7F == 0 {
            if let Some(bar) = pci::bar_info(function.bus, function.device, function.function, index)
            {
                let resource = match bar.kind {
                    PciBarKind::Memory => Resource::Mmio {
                        bar: index,
                        base: bar.base,
                        len: bar.len,
                    },
                    PciBarKind::Io => Resource::IoPort {
                        bar: index,
                        base: bar.base as u16,
                        len: bar.len as u16,
                    },
                };
                device = device.with_resource(resource);
                if bar.is_64bit {
                    index += 1;
                }
            }
            index += 1;
        }
        if register_device(device).is_ok() {
            registered += 1;
        }
    });
    registered
}
