// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Structured x86_64 page-fault classification (TASK-14 Phase B).
//!
//! The #PF error code is decoded once here so the exception path, the
//! demand-zero resolver and the tests agree on the meaning of every bit.
//! Classification is pure and never consults page tables.

/// High-level class of a page fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultClass {
    /// The translation is absent (the page is not present).
    NotPresent,
    /// The translation exists but the access rights forbid this access.
    Protection,
    /// A reserved bit was set in a paging-structure entry.
    ReservedBit,
    /// Shadow-stack (CET) violation.
    ShadowStack,
}

impl FaultClass {
    pub fn name(self) -> &'static str {
        match self {
            FaultClass::NotPresent => "not-present",
            FaultClass::Protection => "protection",
            FaultClass::ReservedBit => "reserved-bit",
            FaultClass::ShadowStack => "shadow-stack",
        }
    }
}

/// Decoded #PF error code (Intel SDM Vol. 3, "Page-Fault Error Code").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageFaultError {
    raw: u64,
}

impl PageFaultError {
    pub fn new(raw: u64) -> Self {
        Self { raw }
    }

    /// Bit 0: the fault was caused by a present page (protection) rather than
    /// an absent translation.
    pub fn present(&self) -> bool {
        self.raw & 1 != 0
    }

    /// Bit 1: the access was a write.
    pub fn write(&self) -> bool {
        self.raw & 2 != 0
    }

    /// Bit 2: the access came from user mode.
    pub fn user(&self) -> bool {
        self.raw & 4 != 0
    }

    /// Bit 3: a reserved bit was set in a paging-structure entry.
    pub fn reserved(&self) -> bool {
        self.raw & 8 != 0
    }

    /// Bit 4: the access was an instruction fetch.
    pub fn instruction_fetch(&self) -> bool {
        self.raw & 16 != 0
    }

    /// Bit 5: protection-key violation.
    pub fn protection_key(&self) -> bool {
        self.raw & 32 != 0
    }

    /// Bit 6: shadow-stack access fault.
    pub fn shadow_stack(&self) -> bool {
        self.raw & 64 != 0
    }

    /// Classify the fault. Shadow-stack and reserved-bit violations take
    /// precedence over the generic present/not-present split.
    pub fn class(&self) -> FaultClass {
        if self.shadow_stack() {
            FaultClass::ShadowStack
        } else if self.reserved() {
            FaultClass::ReservedBit
        } else if self.present() {
            FaultClass::Protection
        } else {
            FaultClass::NotPresent
        }
    }
}

/// Print one structured `[pf]` line for a fault that is about to be fatal or
/// delivered to a user exception handler.
pub fn print_report(address: u64, error_code: u64, from_user: bool) {
    let error = PageFaultError::new(error_code);
    crate::kprintln!(
        "  [pf] addr={:#x} origin={} class={} write={} user={} ifetch={} reserved={} pk={} shadow_stack={}",
        address,
        if from_user { "user" } else { "kernel" },
        error.class().name(),
        error.write(),
        error.user(),
        error.instruction_fetch(),
        error.reserved(),
        error.protection_key(),
        error.shadow_stack()
    );
}
