//! FAT table entry read/write and free cluster search.

use crate::drivers::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::fs::fat::bpb::{fat_offset_for, fat_sector_for, FatGeometry};

/// Baca satu entri FAT (next cluster, atau EOC).
pub fn read_fat_entry<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    cluster: u32,
) -> Result<u32, BlockError> {
    let sector = fat_sector_for(geometry, cluster);
    let offset = fat_offset_for(geometry, cluster);
    let mut buf = [0u8; SECTOR_SIZE];
    dev.read_sector(sector, &mut buf)?;
    if geometry.fat12 {
        let raw = u16::from_le_bytes([buf[offset], buf[offset + 1]]) as u32;
        let entry = if cluster % 2 == 0 { raw & 0xFFF } else { raw >> 4 };
        Ok(entry)
    } else {
        Ok(u16::from_le_bytes([buf[offset], buf[offset + 1]]) as u32)
    }
}

/// Tulis satu entri FAT.
pub fn write_fat_entry<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    cluster: u32,
    value: u32,
) -> Result<(), BlockError> {
    let sector = fat_sector_for(geometry, cluster);
    let offset = fat_offset_for(geometry, cluster);
    let mut buf = [0u8; SECTOR_SIZE];
    dev.read_sector(sector, &mut buf)?;
    if geometry.fat12 {
        let raw = u16::from_le_bytes([buf[offset], buf[offset + 1]]) as u32;
        let new_raw = if cluster % 2 == 0 {
            (raw & 0xF000) | (value & 0xFFF)
        } else {
            (raw & 0x0FFF) | ((value << 4) & 0xF000)
        };
        buf[offset] = new_raw as u8;
        buf[offset + 1] = (new_raw >> 8) as u8;
    } else {
        let val16 = value as u16;
        buf[offset] = val16 as u8;
        buf[offset + 1] = (val16 >> 8) as u8;
    }
    dev.write_sector(sector, &buf)
}

/// Cari kluster bebas pertama dari `start`.
pub fn find_free_cluster<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    mut start: u32,
) -> Result<u32, BlockError> {
    if start < 2 {
        start = 2;
    }
    let mut cluster = start;
    while cluster < geometry.cluster_count + 2 {
        let entry = read_fat_entry(dev, geometry, cluster)?;
        if entry == 0 {
            return Ok(cluster);
        }
        cluster += 1;
    }
    Err(BlockError::NotReady)
}
