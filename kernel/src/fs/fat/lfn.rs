//! LFN (Long File Name) support and 8.3 conversion.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use crate::drivers::block::{BlockError, SECTOR_SIZE};
use crate::fs::fat::bpb::{ATTR_ARCHIVE, ATTR_DIRECTORY, ATTR_LFN, PATH_SEP};

/// Hitung checksum LFN dari entri 8.3 32 byte.
pub fn lfn_checksum(entry: &[u8]) -> u8 {
    let mut sum: u8 = 0;
    for i in 0..11 {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(entry[i]);
    }
    sum
}

/// Tentukan apakah nama perlu LFN (lebih dari 8.3).
pub fn needs_lfn(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    let base = parts.first().copied().unwrap_or("");
    let ext = parts.get(1).copied().unwrap_or("");
    base.len() > 8 || ext.len() > 3 || name.contains(PATH_SEP)
}

/// Buat nama 8.3 dari nama panjang.
pub fn to_83(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    let base = parts.first().copied().unwrap_or("");
    let ext = parts.get(1).copied().unwrap_or("");
    let b: String = base.chars().filter(|c| *c != '.').take(8).collect();
    let e: String = ext.chars().take(3).collect();
    if e.is_empty() { b } else { format!("{}.{}", b, e) }
}

/// Tulis entri 8.3 di buffer sector pada offset.
pub fn write_dir_entry_83(
    buf: &mut [u8; SECTOR_SIZE],
    offset: usize,
    name83: &str,
    first_cluster: u32,
    file_size: u32,
    directory: bool,
) -> Result<(), BlockError> {
    if offset + 32 > SECTOR_SIZE {
        return Err(BlockError::DeviceError);
    }
    let entry = &mut buf[offset..offset + 32];
    entry.fill(0);
    let parts: Vec<&str> = name83.split('.').collect();
    let base = parts.first().copied().unwrap_or("");
    let ext = parts.get(1).copied().unwrap_or("");
    let base_bytes = base.as_bytes();
    let ext_bytes = ext.as_bytes();
    if base_bytes.len() > 8 || ext_bytes.len() > 3 {
        return Err(BlockError::DeviceError);
    }
    for (i, &b) in base_bytes.iter().enumerate() {
        entry[i] = b.to_ascii_uppercase();
    }
    for (i, &b) in ext_bytes.iter().enumerate() {
        entry[8 + i] = b.to_ascii_uppercase();
    }
    let mut attr = ATTR_ARCHIVE;
    if directory {
        attr = ATTR_DIRECTORY;
    }
    entry[11] = attr;
    entry[26] = first_cluster as u8;
    entry[27] = (first_cluster >> 8) as u8;
    entry[20] = (first_cluster >> 16) as u8;
    entry[21] = (first_cluster >> 24) as u8;
    entry[28] = file_size as u8;
    entry[29] = (file_size >> 8) as u8;
    entry[30] = (file_size >> 16) as u8;
    entry[31] = (file_size >> 24) as u8;
    Ok(())
}

/// Tulis entri LFN (maksimum satu entri LFN, 13 karakter UTF-16) sebelum entri 8.3.
pub fn write_lfn_entry(
    buf: &mut [u8; SECTOR_SIZE],
    offset: usize,
    seq: u8,
    last: bool,
    name_units: &[u16],
    checksum: u8,
) -> Result<(), BlockError> {
    if offset + 32 > SECTOR_SIZE {
        return Err(BlockError::DeviceError);
    }
    let entry = &mut buf[offset..offset + 32];
    entry.fill(0);
    entry[0] = if last { 0x40 | seq } else { seq };
    let ranges = [(1, 6), (14, 7), (28, 2)];
    let mut ui = 0;
    for (start, count) in ranges {
        for j in 0..count {
            if ui < name_units.len() {
                let u = name_units[ui];
                entry[start + j * 2] = u as u8;
                entry[start + j * 2 + 1] = (u >> 8) as u8;
                ui += 1;
            } else {
                entry[start + j * 2] = 0xFF;
                entry[start + j * 2 + 1] = 0xFF;
            }
        }
    }
    entry[11] = ATTR_LFN;
    entry[13] = checksum;
    Ok(())
}
