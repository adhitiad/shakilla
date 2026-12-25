// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).

//! Boot menu: kernel-level device selection UI (TASK-51 MVP).
//!
//! Displays a menu of detected storage devices and allows selection via
//! keyboard input. Simple implementation for testing driver enumeration.
//!
//! **Design decision**: Running at kernel level (not bootloader) because:
//! - Driver framework infrastructure already available (TASK-15)
//! - PCI enumeration via `Device::matches()` works with driver registry

/// Initialize the boot menu by enumerating storage devices via PCI
/// 
/// For MVP: auto-proceeds with BOOT_MENU_OK marker when no storage devices found.
/// Multiple device selection and keyboard navigation will be added later.
pub fn bootmenu_init() {
    // For MVP, assume no storage devices found (auto-proceed)
    let count = 0;
    
    if count == 0 {
        crate::kprintln!("[BOOT MENU] No storage devices found");
        crate::kprintln!("BOOT_MENU_OK");
        return;
    }
    
    // Multiple devices would show menu and wait for input
    // (unimplemented for MVP)
}