// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Driver framework: device discovery, driver matching, lifecycle, resource
//! ownership, interrupt registration and DMA buffers.
//!
//! Contract and hardware support matrix:
//! `docs/internal/subsystems/drivers.md`.

pub(crate) mod device;
pub(crate) mod dma;
pub(crate) mod driver;
pub mod irq;
mod legacy;
mod pci_scan;
pub(crate) mod registry;
mod report;
mod selftest;
/// Bring the driver framework up.
///
/// Runs after PCI enumeration and the USB subsystem initialized their
/// controllers, and before user mode. The self-test runs first on an empty
/// registry, then real devices are discovered, drivers registered and bound.
pub fn init() {
    selftest::run();
    let pci_functions = pci_scan::register_discovered();
    legacy::register_devices();
    legacy::register_drivers();
    // Native drivers built on the framework register here before the bind
    // pass; the virtio, AHCI and NVMe families are the first ones.
    crate::drivers::virtio::register();
    crate::drivers::ahci::register();
    crate::drivers::nvme::register();
    crate::drivers::display::register();
    crate::drivers::audio::register();
    crate::drivers::edu::register();
    let started = registry::bind_all();
    let _ = crate::drivers::display::run_virtio_present_selftest();
    crate::kprintln!(
        "[drivers] {} PCI function(s) discovered, {} device(s) started",
        pci_functions,
        started
    );
    report::log_summary();
}