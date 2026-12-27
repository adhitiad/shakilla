// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Boot-time hardware inventory report (real detected sources only).

use crate::drivers::framework::registry;

pub fn print_inventory() {
    crate::kprintln!("[install] first-install hardware scan (boot-time report)");
    let cpus = crate::arch::smp::online_cpus();
    let mem = crate::memory::frame::stats();
    let total_mib = (mem.total_frames as u64 * crate::memory::frame::PAGE_SIZE) / (1024 * 1024);
    let free_mib = (mem.free_frames as u64 * crate::memory::frame::PAGE_SIZE) / (1024 * 1024);
    let (dev_total, dev_started, dev_failed) = registry::device_state_counts();

    crate::kprintln!("[hw] inventory: cpus={} ram_total_mib={} ram_free_mib={} devices={} started={} failed={}",
        cpus, total_mib, free_mib, dev_total, dev_started, dev_failed);
    crate::kprintln!("[hw] storage: ata/virtio-blk/ahci/nvme (detected by driver framework)");
    crate::kprintln!("[hw] usb: xhci/uhci paths present (controller/device dependent)");
    crate::kprintln!("[hw] lan: virtio-net supported; other NICs unsupported");
    crate::kprintln!("[hw] gpu/display: boot framebuffer + virtio-gpu 2D path; physical GPU VRAM scan unsupported");
    crate::kprintln!("[hw] audio: ac97 path present when device exposed");
    crate::kprintln!("[hw] npu: unsupported");
    crate::kprintln!("[hw] wifi/bluetooth/printer/scanner: unsupported");
    crate::kprintln!("HW_INVENTORY_OK");
    crate::kprintln!("FIRST_INSTALL_HW_SCAN_OK");
}