//! BPB (BIOS Parameter Block) parsing and volume geometry.

use crate::drivers::block::{BlockError, SECTOR_SIZE};

/// End-of-chain marker (FAT12/16).
pub const FAT_EOC: u32 = 0xFFF8;

/// Atribut entri direktori FAT.
pub const ATTR_READ_ONLY: u8 = 0x01;
pub const ATTR_HIDDEN: u8 = 0x02;
pub const ATTR_SYSTEM: u8 = 0x04;
pub const ATTR_VOLUME_ID: u8 = 0x08;
pub const ATTR_DIRECTORY: u8 = 0x10;
pub const ATTR_ARCHIVE: u8 = 0x20;
pub const ATTR_LFN: u8 = ATTR_READ_ONLY | ATTR_HIDDEN | ATTR_SYSTEM | ATTR_VOLUME_ID; // 0x0F

/// Pemisah path internal.
pub const PATH_SEP: char = '/';

/// Geometri volume dari BPB (sector 0).
#[derive(Debug, Clone, Copy)]
pub struct FatGeometry {
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub reserved_sectors: u16,
    #[allow(dead_code)] // Parsed BPB geometry field retained for TASK-28 validation.
    pub num_fats: u8,
    pub root_entry_count: u16,
    #[allow(dead_code)] // Parsed BPB geometry field retained for TASK-28 validation.
    pub sectors_per_fat: u16,
    pub first_data_sector: u64,
    pub first_root_sector: u64,
    pub cluster_count: u32,
    pub fat12: bool,
}

/// Uraikan BPB dari sector boot.
pub fn parse_bpb(sector: &[u8; SECTOR_SIZE]) -> Result<FatGeometry, BlockError> {
    if sector[510] != 0x55 || sector[511] != 0xAA {
        return Err(BlockError::DeviceError);
    }
    let bytes_per_sector = u16::from_le_bytes([sector[11], sector[12]]);
    if bytes_per_sector != SECTOR_SIZE as u16 {
        return Err(BlockError::DeviceError);
    }
    let sectors_per_cluster = sector[13];
    if sectors_per_cluster == 0 || sectors_per_cluster > 8 {
        return Err(BlockError::DeviceError);
    }
    let reserved_sectors = u16::from_le_bytes([sector[14], sector[15]]);
    let num_fats = sector[16];
    if num_fats == 0 {
        return Err(BlockError::DeviceError);
    }
    let root_entry_count = u16::from_le_bytes([sector[17], sector[18]]);
    let sectors_per_fat = u16::from_le_bytes([sector[22], sector[23]]);
    let total_sectors_16 = u16::from_le_bytes([sector[19], sector[20]]);
    let total_sectors_32 = u32::from_le_bytes([sector[32], sector[33], sector[34], sector[35]]);
    let total_sectors = if total_sectors_16 != 0 {
        total_sectors_16 as u32
    } else {
        total_sectors_32
    } as u64;

    let fat_region_sectors = (num_fats as u64) * (sectors_per_fat as u64);
    let root_dir_sectors = ((root_entry_count as u32) * 32 + (bytes_per_sector as u32 - 1))
        / (bytes_per_sector as u32);
    let first_data_sector =
        (reserved_sectors as u64) + fat_region_sectors + (root_dir_sectors as u64);
    let data_sectors = total_sectors.checked_sub(first_data_sector).ok_or(BlockError::DeviceError)?;
    let cluster_count = data_sectors / (sectors_per_cluster as u64);
    let fat12 = cluster_count < 4085;

    Ok(FatGeometry {
        bytes_per_sector,
        sectors_per_cluster,
        reserved_sectors,
        num_fats,
        root_entry_count,
        sectors_per_fat,
        first_data_sector,
        first_root_sector: (reserved_sectors as u64) + fat_region_sectors,
        cluster_count: cluster_count as u32,
        fat12,
    })
}

/// Sector absolut untuk kluster `cluster` (kluster dimulai dari 2).
pub fn cluster_to_sector(geometry: &FatGeometry, cluster: u32) -> u64 {
    geometry.first_data_sector + ((cluster as u64 - 2) * (geometry.sectors_per_cluster as u64))
}

/// Sector absolut untuk entri FAT `cluster`.
pub fn fat_sector_for(geometry: &FatGeometry, cluster: u32) -> u64 {
    let offset = if geometry.fat12 { cluster * 3 / 2 } else { cluster * 2 };
    (geometry.reserved_sectors as u64) + (offset as u64 / SECTOR_SIZE as u64)
}

/// Offset byte dalam sector FAT untuk entri `cluster`.
pub fn fat_offset_for(geometry: &FatGeometry, cluster: u32) -> usize {
    let offset = if geometry.fat12 { cluster * 3 / 2 } else { cluster * 2 };
    (offset as usize) % SECTOR_SIZE
}
