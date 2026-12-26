// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! FAT12 table round-trip self-test (audit finding 3).
//!
//! The odd-cluster write path kept the wrong nibbles: the keep-mask covered
//! the entry's own stale bits and the value mask truncated the new value to
//! 4 bits, so every odd link of a multi-cluster chain was corrupted and
//! `find_free_cluster` re-issued clusters that were already in use. This
//! test writes and reads back entries of both parities on a RAM-backed
//! device, checks that neighbouring entries in a shared 3-byte block
//! survive, walks a mixed-parity chain, and verifies the free-cluster scan.

use super::bpb::{FatGeometry, FAT_EOC};
use super::table::{find_free_cluster, read_fat_entry, write_fat_entry};
use crate::drivers::block::{BlockDevice, BlockError, SECTOR_SIZE};
use alloc::vec;
use alloc::vec::Vec;

/// RAM-backed block device: a flat array of sectors.
struct RamDevice {
    sectors: Vec<[u8; SECTOR_SIZE]>,
}

impl BlockDevice for RamDevice {
    fn sector_count(&self) -> u64 {
        self.sectors.len() as u64
    }

    fn read_sector(&mut self, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        match self.sectors.get(lba as usize) {
            Some(sector) => {
                *buf = *sector;
                Ok(())
            }
            None => Err(BlockError::OutOfRange),
        }
    }

    fn write_sector(&mut self, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        match self.sectors.get_mut(lba as usize) {
            Some(sector) => {
                *sector = *buf;
                Ok(())
            }
            None => Err(BlockError::OutOfRange),
        }
    }
}

/// Minimal FAT12 geometry: 1 reserved sector, 2 FATs of 1 sector each,
/// 1 root sector (16 entries), then `clusters` data sectors at 1 sector per
/// cluster. Data clusters are numbered from 2.
fn test_geometry(clusters: u32) -> (FatGeometry, RamDevice) {
    let reserved = 1u64;
    let fat_sectors = 2u64;
    let root_sectors = 1u64;
    let total = reserved + fat_sectors + root_sectors + clusters as u64;
    let geometry = FatGeometry {
        bytes_per_sector: SECTOR_SIZE as u16,
        sectors_per_cluster: 1,
        reserved_sectors: reserved as u16,
        num_fats: 2,
        root_entry_count: 16,
        sectors_per_fat: 1,
        first_data_sector: reserved + fat_sectors + root_sectors,
        first_root_sector: reserved + fat_sectors,
        cluster_count: clusters,
        fat12: true,
    };
    (
        geometry,
        RamDevice {
            sectors: vec![[0u8; SECTOR_SIZE]; total as usize],
        },
    )
}

/// A FAT12 entry read back is 12 bits wide, so the EOC marker compares as
/// `FAT_EOC & 0xFFF` (volume code detects it with `>= 0xFF8`).
const EOC12: u32 = FAT_EOC & 0xFFF;

/// Run the FAT12 table self-test. Returns the failed check name on error.
pub fn run() -> Result<(), &'static str> {
    let (geometry, mut dev) = test_geometry(12); // clusters 2..=13

    // Even cluster: write and read back a 12-bit value.
    write_fat_entry(&mut dev, &geometry, 2, 3).map_err(|_| "even-write")?;
    if read_fat_entry(&mut dev, &geometry, 2).map_err(|_| "even-read")? != 3 {
        return Err("even-roundtrip");
    }

    // Odd cluster: the buggy mask truncated the value (4 -> 0) and kept the
    // entry's own stale bits.
    write_fat_entry(&mut dev, &geometry, 3, 4).map_err(|_| "odd-write")?;
    if read_fat_entry(&mut dev, &geometry, 3).map_err(|_| "odd-read")? != 4 {
        return Err("odd-roundtrip");
    }

    // Neighbour preservation: clusters 4 (even) and 5 (odd) share one
    // 3-byte block; each write must leave the other entry intact.
    write_fat_entry(&mut dev, &geometry, 4, 0x123).map_err(|_| "neigh-even-write")?;
    write_fat_entry(&mut dev, &geometry, 5, 0x456).map_err(|_| "neigh-odd-write")?;
    if read_fat_entry(&mut dev, &geometry, 4).map_err(|_| "neigh-even-read")? != 0x123 {
        return Err("neigh-even-clobbered");
    }
    if read_fat_entry(&mut dev, &geometry, 5).map_err(|_| "neigh-odd-read")? != 0x456 {
        return Err("neigh-odd-roundtrip");
    }

    // Odd EOC marker must survive (the buggy mask stored 0x0F00 for it).
    write_fat_entry(&mut dev, &geometry, 5, FAT_EOC).map_err(|_| "odd-eoc-write")?;
    if read_fat_entry(&mut dev, &geometry, 5).map_err(|_| "odd-eoc-read")? != EOC12 {
        return Err("odd-eoc-roundtrip");
    }

    // Mixed-parity chain walk: 6 -> 7 -> 8 -> 9 -> EOC.
    write_fat_entry(&mut dev, &geometry, 6, 7).map_err(|_| "chain-write-6")?;
    write_fat_entry(&mut dev, &geometry, 7, 8).map_err(|_| "chain-write-7")?;
    write_fat_entry(&mut dev, &geometry, 8, 9).map_err(|_| "chain-write-8")?;
    write_fat_entry(&mut dev, &geometry, 9, FAT_EOC).map_err(|_| "chain-write-9")?;
    let expected = [7u32, 8, 9, EOC12];
    let mut cluster = 6u32;
    for (step, want) in expected.iter().enumerate() {
        let next = read_fat_entry(&mut dev, &geometry, cluster).map_err(|_| "chain-read")?;
        if next != *want {
            return Err(if step == 0 {
                "chain-link-1"
            } else if step == 1 {
                "chain-link-2"
            } else if step == 2 {
                "chain-link-3"
            } else {
                "chain-link-eoc"
            });
        }
        cluster = next;
        if next >= 0xFF8 {
            break;
        }
    }

    // Free-cluster scan: clusters 2..=9 are all marked above, so the first
    // free cluster must be 10. With the buggy odd write, cluster 3 read back
    // as 0 and the scan re-issued an in-use cluster.
    match find_free_cluster(&mut dev, &geometry, 2) {
        Ok(found) if found == 10 => Ok(()),
        Ok(found) => {
            let _ = found;
            Err("find-free-reused-in-use")
        }
        Err(_) => Err("find-free-exhausted"),
    }
}