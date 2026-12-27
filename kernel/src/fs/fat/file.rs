//! File data read (following the FAT cluster chain).

use crate::drivers::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::fs::fat::bpb::{cluster_to_sector, FatGeometry};
use crate::fs::fat::dir::DirEntry;
use crate::fs::fat::table::read_fat_entry;
use alloc::vec::Vec;

/// Baca seluruh isi berkas dengan mengikuti rantai kluster.
pub fn read_file<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    entry: &DirEntry,
) -> Result<Vec<u8>, BlockError> {
    if entry.directory || entry.first_cluster == 0 {
        return Ok(Vec::new());
    }
    let mut data = Vec::new();
    let mut cluster = entry.first_cluster;
    let mut remaining = entry.file_size;
    // Track visited clusters to detect cycles in the FAT chain. A cycle would
    // otherwise cause an infinite loop and OOM.
    let mut visited = alloc::collections::BTreeSet::new();
    while cluster >= 2 && remaining > 0 {
        if !visited.insert(cluster) {
            // Cycle detected: cluster already visited in this chain.
            return Err(BlockError::DeviceError);
        }
        let sector = cluster_to_sector(geometry, cluster);
        let sector_bytes = (geometry.sectors_per_cluster as usize) * SECTOR_SIZE;
        let take = remaining.min(sector_bytes as u32) as usize;
        let mut read = 0usize;
        while read < take {
            let sector_index = (read / SECTOR_SIZE) as u64;
            let mut buf = [0u8; SECTOR_SIZE];
            dev.read_sector(sector + sector_index, &mut buf)?;
            let in_sector = (take - read).min(SECTOR_SIZE);
            data.extend_from_slice(&buf[..in_sector]);
            read += in_sector;
        }
        remaining -= take as u32;
        cluster = read_fat_entry(dev, geometry, cluster)?;
        if geometry.fat12 && cluster >= 0xFF8 {
            break;
        }
        if !geometry.fat12 && cluster >= 0xFFF8 {
            break;
        }
    }
    Ok(data)
}
