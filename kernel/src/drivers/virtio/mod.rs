// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Virtio device family built on the driver framework.
//!
//! Only the legacy PCI transport (virtio 0.9.5, I/O BAR0) is implemented:
//! transitional devices expose it, which keeps the transport small enough to
//! audit. The modern (virtio 1.x) capability-based transport is a follow-up.

pub mod blk;
pub mod net;
mod pci;
mod queue;

/// Register the virtio drivers with the framework registry.
pub fn register() {
    let _ = crate::drivers::framework::registry::register_driver(&blk::VIRTIO_BLK_DRIVER);
    let _ = crate::drivers::framework::registry::register_driver(&net::VIRTIO_NET_DRIVER);
}
