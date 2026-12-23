// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! NVMe driver family.
//!
//! `registers` owns the controller register window, `queue` the submission
//! and completion rings with the phase-bit protocol, `controller` the admin
//! commands and sector transfers, and `driver` the framework adapter.
//! Interrupts are not used (polled completion); MSI-X is a follow-up.

pub mod controller;
pub mod driver;
pub mod queue;
pub mod registers;

/// Register the NVMe driver with the framework registry.
pub fn register() {
    let _ = crate::drivers::framework::registry::register_driver(&driver::NVME_DRIVER);
}
