// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! AHCI (SATA) driver family.
//!
//! `hba` owns the HBA/port registers, `controller` the command list, FIS and
//! PRDT data path, and `driver` the framework adapter. Interrupts are not used
//! (polled completion); MSI/MSI-X is a follow-up.

pub mod controller;
pub mod driver;
pub mod hba;

/// Register the AHCI driver with the framework registry.
pub fn register() {
    let _ = crate::drivers::framework::registry::register_driver(&driver::AHCI_DRIVER);
}
