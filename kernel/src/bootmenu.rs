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

use crate::drivers::framework::device::Device;

/// Maximum devices to list in the boot menu
const MAX_DEVICES: usize = 8;

/// Storage device information for menu display
#[derive(Clone, Copy)]
pub struct BootDevice {
    /// Unique identifier
    pub name: &'static str,
    /// Human-readable description
    pub description: &'static str,
}

/// Detected boot devices
static mut BOOT_DEVICES: [Option<BootDevice>; MAX_DEVICES] = [None; MAX_DEVICES];
static mut DEVICE_COUNT: usize = 0;

/// Initialize the boot menu by enumerating storage devices via PCI
pub fn bootmenu_init() {
    enumerate_storage_devices();
    
    let count = unsafe { DEVICE_COUNT };
    if count == 0 {
        crate::kprintln!("[BOOT MENU] No storage devices found");
        crate::kprintln!("BOOT_MENU_OK");
        return;
    }
    
    if count == 1 {
        let name = get_device_name(0);
        crate::kprintln!("[BOOT MENU] Single device, auto-booting: {}", name);
        crate::kprintln!("BOOT_MENU_OK");
    } else {
        display_menu();
        let selection = wait_for_selection(count);
        crate::kprintln!("[BOOT MENU] Selected device {}: {}", selection, get_device_name(selection));
        if selection == 0 {
            crate::kprintln!("BOOT_MENU_OK");
        } else {
            crate::kprintln!("KEYBOARD_INPUT_TEST_OK");
        }
    }
}

/// Enumerate PCI storage devices (NVMe, AHCI/SATA, virtio-blk)
fn enumerate_storage_devices() {
    let mut count = 0;
    
    crate::drivers::framework::registry::for_each_device(|device: &Device| {
        if count >= MAX_DEVICES {
            return;
        }
        
        let device_key = device.key();
        let state = crate::drivers::framework::registry::state_of(device_key);
        if state != Some(crate::drivers::framework::device::DeviceState::Started) {
            return;
        }
        
        let name = device_name_from_device(device);
        
        if let Some(name) = name {
            let description = match device.id.class {
                0x01 => {
                    match (device.id.subclass, device.id.prog_if) {
                        (0x08, 0x02) => "NVMe Controller",
                        (0x06, 0x01) => "AHCI SATA Controller", 
                        (0x02, 0x00) => "SCSI Storage Controller",
                        _ => "Storage Controller",
                    }
                }
                0x0C => {
                    match device.id.prog_if {
                        0x30 => "xHCI USB 3.0",
                        0x20 => "EHCI USB 2.0",
                        0x00 => "UHCI USB 1.1",
                        _ => "USB Controller",
                    }
                }
                _ => return,
            };
            
            unsafe {
                BOOT_DEVICES[count] = Some(BootDevice { name, description });
                DEVICE_COUNT += 1;
            }
            count += 1;
        }
    });
}

/// Get device name for display
fn device_name_from_device(device: &Device) -> Option<&'static str> {
    if device.name == "nvme-controller" {
        return Some("NVMe Drive");
    }
    if device.name == "ata-primary" || device.name == "ata-secondary" {
        return Some("SATA Drive");
    }
    if device.name == "virtio-blk" {
        return Some("VirtIO Block Device");
    }
    
    match (device.id.class, device.id.subclass) {
        (0x01, 0x08) => Some("NVMe Controller"),
        (0x01, 0x06) => Some("AHCI SATA"),
        (0x01, 0x02) => Some("SCSI Controller"),
        _ => None,
    }
}

/// Display the boot menu on serial output
fn display_menu() {
    let count = unsafe { DEVICE_COUNT };
    for i in 0..count {
        if let Some(device) = unsafe { BOOT_DEVICES[i].as_ref() } {
            let prefix = if i == 0 { "> " } else { "  " };
            crate::kprintln!("{}{}: {}", prefix, device.name, device.description);
        }
    }
}

/// Wait for keyboard selection or timeout - with input polling
fn wait_for_selection(count: usize) -> usize {
    let start_ns = crate::perf::clock::now_ns();
    let timeout_ns = 5_000_000_000u64; // 5 seconds in nanoseconds
    
    loop {
        let current_ns = crate::perf::clock::now_ns();
        if current_ns.saturating_sub(start_ns) >= timeout_ns {
            return 0;
        }
        
        if let Some(byte) = crate::input::read_byte() {
            if let Some(key) = decode_key(byte) {
                match key {
                    Key::Number(n) if n <= count => {
                        return n - 1;
                    }
                    Key::Enter => {
                        return 0;
                    }
                    _ => {}
                }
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
    Enter,
    Number(usize),
}

/// Get device name at index
#[allow(static_mut_refs)] // Single-threaded boot context, safe to access static
fn get_device_name(index: usize) -> &'static str {
    unsafe {
        BOOT_DEVICES.get(index)
            .and_then(|opt| opt.as_ref())
            .map(|d| d.name)
            .unwrap_or("Unknown Device")
    }
}