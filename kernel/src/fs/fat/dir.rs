//! Directory listing, traversal, and entry location.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use crate::drivers::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::fs::fat::bpb::{ATTR_DIRECTORY, ATTR_LFN, ATTR_VOLUME_ID, FatGeometry, PATH_SEP};
use crate::fs::fat::table::read_fat_entry;

/// Entri direktori yang telah diurai.
#[derive(Debug, Clone)]
pub struct DirEntry {
    #[allow(dead_code)] // Retained for directory listing in TASK-28.
    pub name: String,
    pub directory: bool,
    pub first_cluster: u32,
    pub file_size: u32,
}

/// Lokasi entri direktori di volume (sektor absolut + offset dalam sektor).
pub struct DirEntryLocation {
    pub sector: u64,
    pub offset: usize,
    pub entry: DirEntry,
}

/// Read a whole directory (root or subdirectory) as a list of entries.
#[allow(dead_code)] // Retained for directory listing in TASK-28.
pub fn read_directory<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    first_cluster: u32,
) -> Result<Vec<DirEntry>, BlockError> {
    let mut entries = Vec::new();
    let mut lfn_parts: Vec<String> = Vec::new();

    let sector = if first_cluster == 0 {
        geometry.first_root_sector
    } else {
        crate::fs::fat::bpb::cluster_to_sector(geometry, first_cluster)
    };
    let sectors_per_cluster = geometry.sectors_per_cluster as u64;
    let root_sectors =
        ((geometry.root_entry_count as u32) * 32 + (geometry.bytes_per_sector as u32 - 1))
            / (geometry.bytes_per_sector as u32);

    let mut cur_sector = sector;
    let mut sectors_read: u64 = 0;
    let max_sectors = if first_cluster == 0 {
        root_sectors as u64
    } else {
        sectors_per_cluster
    };

    while sectors_read < max_sectors {
        let mut buf = [0u8; SECTOR_SIZE];
        dev.read_sector(cur_sector, &mut buf)?;
        for i in (0..SECTOR_SIZE).step_by(32) {
            if buf[i] == 0x00 {
                break;
            }
            if buf[i] == 0xE5 {
                continue;
            }
            let attr = buf[i + 11];
            if attr == ATTR_LFN {
                if let Some(part) = lfn_part(&buf[i..]) {
                    lfn_parts.push(part);
                }
                continue;
            }
            if attr & ATTR_VOLUME_ID != 0 {
                continue;
            }
            let name83 = name83_to_string(&buf[i..i + 11]);
            let directory = attr & ATTR_DIRECTORY != 0;
            let first_cluster =
                (u16::from_le_bytes([buf[i + 26], buf[i + 27]]) as u32)
                    | ((u16::from_le_bytes([buf[i + 20], buf[i + 21]]) as u32) << 16);
            let file_size = u32::from_le_bytes([buf[i + 28], buf[i + 29], buf[i + 30], buf[i + 31]]);
            let name = if !lfn_parts.is_empty() {
                lfn_parts.reverse();
                let combined = lfn_parts.join("");
                lfn_parts.clear();
                combined
            } else {
                name83
            };
            entries.push(DirEntry { name, directory, first_cluster, file_size });
        }
        cur_sector += 1;
        sectors_read += 1;
        if first_cluster != 0 && sectors_read == sectors_per_cluster {
            let next = read_fat_entry(dev, geometry, first_cluster)?;
            let eoc = if geometry.fat12 { next >= 0xFF8 } else { next >= 0xFFF8 };
            if !eoc && next >= 2 {
                cur_sector = crate::fs::fat::bpb::cluster_to_sector(geometry, next);
                sectors_read = 0;
            } else {
                break;
            }
        }
        if first_cluster == 0 && sectors_read >= max_sectors {
            break;
        }
    }
    Ok(entries)
}

/// Extract the long-file-name part from a 32-byte entry.
#[allow(dead_code)] // Used by read_directory for TASK-28 directory listing.
fn lfn_part(entry: &[u8]) -> Option<String> {
    if entry.len() < 32 || entry[11] != crate::fs::fat::bpb::ATTR_LFN {
        return None;
    }
    let mut units: Vec<u16> = Vec::new();
    for &off in &[1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30] {
        if off + 1 < entry.len() {
            units.push(u16::from_le_bytes([entry[off], entry[off + 1]]));
        }
    }
    while units.last() == Some(&0xFFFF) || units.last() == Some(&0) {
        units.pop();
    }
    if units.is_empty() {
        return None;
    }
    let name: String = units
        .iter()
        .flat_map(|&u| char::from_u32(u as u32).into_iter())
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

/// Konversi 11-byte nama 8.3 ke String.
fn name83_to_string(entry: &[u8]) -> String {
    let name = &entry[0..8];
    let ext = &entry[8..11];
    let base: String = name
        .iter()
        .filter(|&&b| b != 0x20 && b != 0)
        .map(|&b| b as char)
        .collect();
    let ext_str: String = ext
        .iter()
        .filter(|&&b| b != 0x20 && b != 0)
        .map(|&b| b as char)
        .collect();
    if ext_str.is_empty() { base } else { format!("{}.{}", base, ext_str) }
}

/// Find an entry by name (case-insensitive).
#[allow(dead_code)] // Retained for directory lookup in TASK-28.
pub fn find_entry<'a>(entries: &'a [DirEntry], target: &str) -> Option<&'a DirEntry> {
    entries.iter().find(|e| e.name.eq_ignore_ascii_case(target))
}

/// Traverse path `C:/Shakilla/a/b/c.txt` dan mengembalikan lokasi entri terakhir
/// (sektor absolut + offset dalam sektor, untuk pembaruan in-place di disk).
pub fn find_entry_location<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    path: &str,
) -> Result<Option<DirEntryLocation>, BlockError> {
    let parts: Vec<&str> = path.split(PATH_SEP).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Ok(None);
    }

    let mut cur_cluster: u32 = 0;
    let mut cur_sector = geometry.first_root_sector;

    for (idx, part) in parts.iter().enumerate() {
        let last = idx == parts.len() - 1;
        let max_sectors = if cur_cluster == 0 {
            ((geometry.root_entry_count as u64) * 32
                + (geometry.bytes_per_sector as u64 - 1))
                / (geometry.bytes_per_sector as u64)
        } else {
            geometry.sectors_per_cluster as u64
        };

        let mut found: Option<DirEntryLocation> = None;
        let mut sector = cur_sector;
        let mut sectors_read: u64 = 0;
        let mut lfn_parts: Vec<String> = Vec::new();
        while sectors_read < max_sectors {
            let mut buf = [0u8; SECTOR_SIZE];
            dev.read_sector(sector, &mut buf)?;
            for i in (0..SECTOR_SIZE).step_by(32) {
                if buf[i] == 0x00 {
                    lfn_parts.clear();
                    break;
                }
                if buf[i] == 0xE5 {
                    lfn_parts.clear();
                    continue;
                }
                let attr = buf[i + 11];
                if attr == crate::fs::fat::bpb::ATTR_LFN {
                    if let Some(p) = lfn_part(&buf[i..]) {
                        lfn_parts.push(p);
                    }
                    continue;
                }
                if attr & crate::fs::fat::bpb::ATTR_VOLUME_ID != 0 {
                    lfn_parts.clear();
                    continue;
                }
                let name83 = name83_to_string(&buf[i..i + 11]);
                let lfn_name = if !lfn_parts.is_empty() {
                    lfn_parts.reverse();
                    let combined = lfn_parts.join("");
                    lfn_parts.clear();
                    Some(combined)
                } else {
                    None
                };
                let matched = name83.eq_ignore_ascii_case(*part)
                    || lfn_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(*part));
                if matched {
                    let directory = attr & crate::fs::fat::bpb::ATTR_DIRECTORY != 0;
                    let first_cluster =
                        (u16::from_le_bytes([buf[i + 26], buf[i + 27]]) as u32)
                            | ((u16::from_le_bytes([buf[i + 20], buf[i + 21]]) as u32) << 16);
                    let file_size = u32::from_le_bytes([buf[i + 28], buf[i + 29], buf[i + 30], buf[i + 31]]);
                    found = Some(DirEntryLocation {
                        sector,
                        offset: i,
                        entry: DirEntry {
                            name: (*part).to_string(),
                            directory,
                            first_cluster,
                            file_size,
                        },
                    });
                    break;
                }
            }
            if found.is_some() {
                break;
            }
            sector += 1;
            sectors_read += 1;
            if cur_cluster != 0 && sectors_read == max_sectors {
                break;
            }
        }

        let loc = match found {
            Some(l) => l,
            None => return Ok(None),
        };

        if last {
            return Ok(Some(loc));
        }
        if !loc.entry.directory {
            return Ok(None);
        }
        cur_cluster = loc.entry.first_cluster;
        cur_sector = crate::fs::fat::bpb::cluster_to_sector(geometry, cur_cluster);
    }
    Ok(None)
}

/// Cari run slot kosong kontigu (untuk 8.3 + LFN). Mengembalikan
/// (sektor, offset_entri_83) tempat `needed` entri berurutan berakhir di
/// offset_entri_83 dan semuanya kosong.
pub fn find_dir_slot<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    first_cluster: u32,
    needed: usize,
) -> Result<Option<(u64, usize)>, BlockError> {
    let needed = needed.max(1);
    let sector = if first_cluster == 0 {
        geometry.first_root_sector
    } else {
        crate::fs::fat::bpb::cluster_to_sector(geometry, first_cluster)
    };
    let sectors_per_cluster = geometry.sectors_per_cluster as u64;
    let root_sectors =
        ((geometry.root_entry_count as u32) * 32 + (geometry.bytes_per_sector as u32 - 1))
            / (geometry.bytes_per_sector as u32);
    let max_sectors = if first_cluster == 0 { root_sectors as u64 } else { sectors_per_cluster };

    let mut cur_sector = sector;
    let mut sectors_read: u64 = 0;
    while sectors_read < max_sectors {
        let mut buf = [0u8; SECTOR_SIZE];
        dev.read_sector(cur_sector, &mut buf)?;
        let mut run = 0usize;
        for i in (0..SECTOR_SIZE).step_by(32) {
            let free = buf[i] == 0x00 || buf[i] == 0xE5;
            if free {
                run += 1;
                if run >= needed {
                    return Ok(Some((cur_sector, i)));
                }
                if buf[i] == 0x00 {
                    // Rest of directory is free; contiguous from here onward.
                    // But our run may have started earlier; if not enough, there is no
                    // later non-free entry in this sector to extend.
                    // Continue counting in case needed is larger.
                }
            } else {
                run = 0;
            }
        }
        cur_sector += 1;
        sectors_read += 1;
        if first_cluster != 0 && sectors_read == sectors_per_cluster {
            break;
        }
    }
    Ok(None)
}
