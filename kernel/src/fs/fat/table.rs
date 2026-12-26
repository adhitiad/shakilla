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
    let (b0, b1) = if offset + 1 < SECTOR_SIZE {
        (buf[offset], buf[offset + 1])
    } else {
        let mut buf2 = [0u8; SECTOR_SIZE];
        dev.read_sector(sector + 1, &mut buf2)?;
        (buf[offset], buf2[0])
    };
    if geometry.fat12 {
        let raw = u16::from_le_bytes([b0, b1]) as u32;
        let entry = if cluster % 2 == 0 { raw & 0xFFF } else { raw >> 4 };
        Ok(entry)
    } else {
        Ok(u16::from_le_bytes([b0, b1]) as u32)
    }
}

/// Tulis satu entri FAT ke semua salinan FAT.
pub fn write_fat_entry<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    cluster: u32,
    value: u32,
) -> Result<(), BlockError> {
    let sector = fat_sector_for(geometry, cluster);
    let offset = fat_offset_for(geometry, cluster);
    for fat_copy in 0..geometry.num_fats as u64 {
        let fat_sector = sector + fat_copy * geometry.sectors_per_fat as u64;
        let mut buf = [0u8; SECTOR_SIZE];
        dev.read_sector(fat_sector, &mut buf)?;
        let crosses = offset + 1 >= SECTOR_SIZE;
        let mut buf2 = [0u8; SECTOR_SIZE];
        if crosses {
            dev.read_sector(fat_sector + 1, &mut buf2)?;
        }
        let b0 = buf[offset];
        let b1 = if crosses { buf2[0] } else { buf[offset + 1] };
        let raw = u16::from_le_bytes([b0, b1]) as u32;
        let new_raw = if geometry.fat12 {
            if cluster % 2 == 0 {
                (raw & 0xF000) | (value & 0xFFF)
            } else {
                (raw & 0x000F) | ((value & 0xFFF) << 4)
            }
        } else {
            value & 0xFFFF
        };
        let bytes = (new_raw as u16).to_le_bytes();
        buf[offset] = bytes[0];
        if crosses {
            buf2[0] = bytes[1];
            dev.write_sector(fat_sector, &buf)?;
            dev.write_sector(fat_sector + 1, &buf2)?;
        } else {
            buf[offset + 1] = bytes[1];
            dev.write_sector(fat_sector, &buf)?;
        }
    }
    Ok(())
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
