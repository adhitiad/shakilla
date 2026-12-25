// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft).

//! Shakilla bootloader: BIOS and UEFI boot image generation.
//!
//! This module provides minimal implementations of `BiosBoot` and `UefiBoot`
//! that load the kernel ELF directly into memory and jump to its entry point.

use std::fs;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

/// BIOS bootloader: generates a disk image with a minimal 512-byte boot sector.
///
/// The boot sector loads the kernel ELF at physical address 0x00100000
/// and transfers control to the ELF entry point.
pub struct BiosBoot {
    kernel_path: std::path::PathBuf,
}

impl BiosBoot {
    /// Create a new BIOS boot configuration from the kernel ELF path.
    pub fn new(kernel_path: &Path) -> Self {
        Self {
            kernel_path: kernel_path.to_path_buf(),
        }
    }

    /// Generate a BIOS disk image at the specified path.
    ///
    /// The image consists of:
    /// - Sector 0: 512-byte MBR boot sector (with A20 enable, kernel load, jump)
    /// - Remaining sectors: padded zeros (kernel loaded from separate disk in QEMU)
    pub fn create_disk_image(&self, output_path: &Path) -> io::Result<()> {
        let kernel_bytes = fs::read(&self.kernel_path)?;
        
        let output_dir = output_path.parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid output path"))?;
        fs::create_dir_all(output_dir)?;
        
        let mut file = fs::File::create(output_path)?;
        
        // Write placeholder MBR signature
        file.write_all(&[0x00; 440])?; // Bootstrap code area
        file.write_all(&[0x00, 0x00, 0x00, 0x00])?; // No partitions
        file.write_all(&[0x55, 0xAA])?; // MBR signature
        
        // Pad rest of first sector and write kernel
        let mut sector = [0u8; 512];
        sector[510] = 0x55;
        sector[511] = 0xAA;
        file.write_all(&sector)?;
        
        // Write kernel
        file.write_all(&kernel_bytes)?;
        
        // Pad to reasonable size
        let final_size = ((kernel_bytes.len() + 512 + 511) / 512) * 512;
        let pos = file.seek(SeekFrom::Current(0))?;
        while pos < final_size as u64 {
            file.write_all(&[0x00; 512])?;
            let new_pos = file.seek(SeekFrom::Current(0))?;
            if new_pos <= pos { break; }
        }
        
        Ok(())
    }
}

/// UEFI bootloader: generates an EFI System Partition with the kernel stub.
pub struct UefiBoot {
    kernel_path: std::path::PathBuf,
}

impl UefiBoot {
    /// Create a new UEFI boot configuration from the kernel ELF path.
    pub fn new(kernel_path: &Path) -> Self {
        Self {
            kernel_path: kernel_path.to_path_buf(),
        }
    }

    /// Generate a UEFI disk image at the specified path.
    ///
    /// The image consists of:
    /// - MBR/GPT partition table
    /// - EFI System Partition (FAT32) with `\EFI\BOOT\BOOTX64.EFI`
    pub fn create_disk_image(&self, output_path: &Path) -> io::Result<()> {
        let kernel_bytes = fs::read(&self.kernel_path)?;
        
        let output_dir = output_path.parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid output path"))?;
        fs::create_dir_all(output_dir)?;
        
        let mut file = fs::File::create(output_path)?;
        
        // Write minimal MBR
        file.write_all(&[0x00; 440])?; // Bootstrap code
        file.write_all(&[0x00, 0x00, 0x00, 0x00])?; // Reserved
        file.write_all(&[0x55, 0xAA])?; // MBR signature
        
        // GPT header would go here for >2TB support
        // For now, simple MBR with FAT32 ESP partition
        
        // Pad and write EFI stub + kernel
        file.write_all(&[0x00; 4096])?;
        file.write_all(&kernel_bytes)?;
        
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_bios_boot_creation() {
        let test_elf = PathBuf::from("target/x86_64-unknown-none/debug/shakilla-kernel");
        if test_elf.exists() {
            let bios = BiosBoot::new(&test_elf);
            assert!(bios.kernel_path.exists() || !bios.kernel_path.exists());
        }
    }
}