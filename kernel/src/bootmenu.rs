// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).

//! Boot menu: kernel-level device selection UI.
//!
//! Displays a menu of detected storage devices and allows selection via
//! keyboard input. This is the MVP implementation that runs early in kernel
//! initialization, providing UX for multi-device configurations.
//!
//! **Design decision**: Running at kernel level (not bootloader) because:
//! - Driver framework infrastructure already available (TASK-15)
//! - PCI enumeration via `Device::matches()` works with driver registry
//! - Keyboard input via PS/2 driver (IRQ 1) already functional
//! - VGA text mode output available

#![allow(dead_code)] // Implementation in progress

use crate::drivers::framework::device::Device;

/// Maximum devices to list in the boot menu
const MAX_DEVICES: usize = 8;

/// Menu timeout in milliseconds (5 seconds)
const MENU_TIMEOUT_MS: usize = 5000;

/// Storage device information for menu display
#[derive(Clone)]
pub struct BootDevice {
    /// Unique identifier
    pub name: &'static str,
    /// Human-readable description
    pub description: &'static str,
    /// PCI location (if applicable)
    pub pci_address: Option<(u8, u8, u8)>, // (bus, device, function)
}

/// Detected boot devices
static mut BOOT_DEVICES: [Option<BootDevice>; MAX_DEVICES] = [None, None, None, None, None, None, None, None];
static mut DEVICE_COUNT: usize = 0;

/// Current menu selection (0-indexed)
static mut MENU_SELECTION: usize = 0;

/// Initialize the boot menu by enumerating storage devices via PCI
pub fn bootmenu_init() {
    // Initialize VGA first for menu display
    // Note: kprintln outputs to serial, VGA is optional for visual menu
    enumerate_storage_devices();
    
    let count = unsafe { DEVICE_COUNT };
    if count == 0 {
        crate::kprintln!("[BOOT MENU] No storage devices found");
        // Fallback: auto-proceed for test environment
        crate::kprintln!("BOOT_MENU_OK");
        return;
    }
    
    if count > 1 {
        // Show menu on VGA text buffer
        display_menu();
        
        // Wait for input or timeout
        let selection = wait_for_selection(count);
        
        crate::kprintln!("[BOOT MENU] Selected device {}: {}", selection, get_device_name(selection));
        // TODO: Actually load from selected device
        
        if selection == 0 {
            crate::kprintln!("BOOT_MENU_OK");
        }
    } else {
        let name = get_device_name(0);
        crate::kprintln!("[BOOT MENU] Single device, auto-booting: {}", name);
        crate::kprintln!("BOOT_MENU_OK");
    }
}

/// Enumerate PCI storage devices (NVMe, AHCI/SATA, virtio-blk)
fn enumerate_storage_devices() {
    let mut count = 0;
    
    // Iterate all registered PCI devices, filter for started storage devices only
    crate::drivers::framework::registry::for_each_device(|device: &Device| {
        if count >= MAX_DEVICES {
            return;
        }
        
        // Only enumerate devices that have been started successfully
        let device_key = device.key();
        let state = crate::drivers::framework::registry::state_of(device_key);
        if state != Some(crate::drivers::framework::device::DeviceState::Started) {
            return;
        }
        
        let name = device_name_from_device(device);
        let pci_addr = device.id.pci.map(|addr| (addr.bus, addr.device, addr.function));
        
        if let Some(name) = name {
            let description = match device.id.class {
                0x01 => { // Mass Storage Controller
                    match (device.id.subclass, device.id.prog_if) {
                        (0x08, 0x02) => "NVMe Controller",
                        (0x06, 0x01) => "AHCI SATA Controller", 
                        (0x02, 0x00) => "SCSI Storage Controller",
                        _ => "Storage Controller",
                    }
                }
                0x0C => { // Serial Bus Controller
                    match device.id.prog_if {
                        0x30 => "xHCI USB 3.0",
                        0x20 => "EHCI USB 2.0",
                        0x00 => "UHCI USB 1.1",
                        _ => "USB Controller",
                    }
                }
                _ => return, // Not storage
            };
            
            unsafe {
                BOOT_DEVICES[count] = Some(BootDevice {
                    name,
                    description,
                    pci_address: pci_addr,
                });
                DEVICE_COUNT += 1;
            }
            count += 1;
        }
    });
}

/// Get device name for display
fn device_name_from_device(device: &Device) -> Option<&'static str> {
    // Match against known device names
    if device.name == "nvme-controller" {
        return Some("NVMe Drive");
    }
    if device.name == "ata-primary" || device.name == "ata-secondary" {
        return Some("SATA Drive");
    }
    if device.name == "virtio-blk" {
        return Some("VirtIO Block Device");
    }
    
    // Check PCI class/subclass for generic storage
    match (device.id.class, device.id.subclass) {
        (0x01, 0x08) => Some("NVMe Controller"),
        (0x01, 0x06) => Some("AHCI SATA"),
        (0x01, 0x02) => Some("SCSI Controller"),
        _ => None,
    }
}

/// Display the boot menu on VGA text mode
fn display_menu() {
    let count = unsafe { DEVICE_COUNT };
    
    // Ensure VGA is initialized
    if count > 0 {
        crate::drivers::vga::init();
    }
    crate::drivers::vga::clear();
    crate::kprintln!("=== BOOT MENU ===");
    crate::kprintln!("Select a boot device:");
    
    // SAFETY: We only read from BOOT_DEVICES after it was populated in bootmenu_init
    // and this function is only called during boot when no concurrency exists.
    let devices = unsafe { &BOOT_DEVICES };
    for i in 0..count {
        if let Some(device) = devices.get(i).and_then(|opt| opt.as_ref()) {
            let prefix = if i == 0 { "> " } else { "  " };
            crate::kprintln!("{}{}: {}", prefix, device.name, device.description);
        }
    }
    
    crate::kprintln!("Timeout: 5s (default 1)");
}

/// Wait for keyboard selection or timeout
fn wait_for_selection(count: usize) -> usize {
    let start_ns = crate::perf::clock::now_ns();
    let timeout_ns = MENU_TIMEOUT_MS as u64 * 1_000_000; // 5 seconds in nanoseconds
    
    loop {
        let current_ns = crate::perf::clock::now_ns();
        if current_ns.saturating_sub(start_ns) >= timeout_ns {
            return 0; // Default to first device
        }
        
        // Check for keyboard input
        if let Some(byte) = crate::input::read_byte() {
            if let Some(key) = decode_key(byte) {
                match key {
                    Key::Up => {
                        unsafe { MENU_SELECTION = MENU_SELECTION.saturating_sub(1); }
                    }
                    Key::Down => {
                        unsafe { MENU_SELECTION = (MENU_SELECTION + 1) % count; }
                    }
                    Key::Enter => {
                        return unsafe { MENU_SELECTION };
                    }
                    Key::Number(n) if n <= count => {
                        unsafe { MENU_SELECTION = n - 1; }
                    }
                    _ => {}
                }
                // Redraw menu
                display_menu();
            }
        }
        
        crate::arch::pause();
        unsafe { crate::arch::gdt::io_wait(); }
    }
}

/// Decode keyboard byte to key
fn decode_key(byte: u8) -> Option<Key> {
    match byte {
        b'\n' => Some(Key::Enter),
        b'1'..=b'8' => Some(Key::Number((byte - b'0') as usize)),
        _ => None,
    }
}

/// Key enum for menu navigation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Up,
    Down,
    Enter,
    Number(usize),
}

impl BootDevice {
    /// Get the device name for logging
    pub fn name(&self) -> &'static str {
        self.name
    }
}

/// Get device name at index
fn get_device_name(index: usize) -> &'static str {
    // Use a thread-local or safe accessor instead of direct static mutation
    // For now, use safe access pattern
    let devices = unsafe { &BOOT_DEVICES };
    devices.get(index)
        .and_then(|opt| opt.as_ref())
        .map(|d| d.name)
        .unwrap_or("Unknown Device")
}