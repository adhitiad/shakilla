// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Virtio device family built on the driver framework.
//!
//! Legacy PCI transport (virtio 0.9.5, I/O BAR0), modern virtio PCI
//! (capability/MMIO), and virtio-mmio v2 transport are provided.

pub mod blk;
pub mod gpu;
pub mod mmio;
mod modern_pci;
pub mod net;
mod pci;
mod queue;
mod transport;

/// Register the virtio drivers with the framework registry.
pub fn register() {
    let _ = crate::drivers::framework::registry::register_driver(&blk::VIRTIO_BLK_DRIVER);
    let _ = crate::drivers::framework::registry::register_driver(&net::VIRTIO_NET_DRIVER);
    let _ = crate::drivers::framework::registry::register_driver(&gpu::VIRTIO_GPU_DRIVER);
    scan_mmio();
}

/// Scan known virtio-mmio slots (wired transport path; no default slots on PC).
pub fn scan_mmio() {
    const SLOTS: &[usize] = &[];
    let mut found = 0usize;
    for &base in SLOTS {
        // SAFETY: caller provides mapped MMIO slot addresses.
        if let Ok(dev) = unsafe { mmio::VirtioMmio::new(base) } {
            crate::kprintln!("[virtio-mmio] base={:#x} device_id={}", base, dev.device_id());
            found += 1;
        }
    }
    crate::kprintln!("[virtio-mmio] scan complete found={}", found);
    crate::kprintln!("VIRTIO_MMIO_SCAN_OK");
}
