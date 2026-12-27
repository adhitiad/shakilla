//! Volume writable global di atas block device (ATA PIO provisional).
//!
//! Volume ini menyatukan akses tulis-baca berkas persisten. Mendukung root
//! directory dan subdirectory satu level (cukup untuk uji persistensi dan
//! test conformance). Subdirectory dalam, delete, rename ditunda ke TASK-28.
//! Semua operasi memerlukan `&mut self` karena block device tidak aman untuk
//! diakses bersamaan tanpa kunci.

use crate::drivers::block::{AnyBlock, AtaPio, BlockDevice, BlockError, VirtioBlkBlock, SECTOR_SIZE};
use crate::fs::fat::{
    cluster_to_sector, find_dir_slot, find_entry_location,
    read_fat_entry, read_file, needs_lfn, to_83, write_dir_entry_83, write_fat_entry,
    write_lfn_entry, FAT_EOC, lfn_checksum, FatGeometry,
};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Handle berkas terbuka pada volume.
pub struct OpenFile {
    /// Kluster pertama berkas.
    pub first_cluster: u32,
    /// Offset baca/tulis saat ini (byte dari awal berkas).
    pub offset: u64,
    /// Ukuran berkas (byte).
    pub size: u32,
    /// Apakah direktori.
    pub directory: bool,
    /// Nama berkas (relatif root, untuk memperbarui entri direktori).
    pub name: String,
}

/// Volume tunggal.
pub struct Volume<B: BlockDevice> {
    device: B,
    geometry: FatGeometry,
}

impl Volume<AnyBlock> {
    /// Inisialisasi volume persist: coba virtio-blk lalu ATA PIO (slave/master).
    pub fn init() -> Result<Self, BlockError> {
        let mut vblk = VirtioBlkBlock::new();
        match vblk.init() {
            Ok(()) => {
                let mut buf = [0u8; SECTOR_SIZE];
                match vblk.read_sector(0, &mut buf) {
                    Ok(()) => match crate::fs::fat::parse_bpb(&buf) {
                        Ok(geometry) => {
                            return Ok(Self {
                                device: AnyBlock::Virtio(vblk),
                                geometry,
                            });
                        }
                        Err(e) => {
                            crate::kprintln!("[boot] volume: virtio-blk BPB parse failed ({:?})", e);
                        }
                    },
                    Err(e) => {
                        crate::kprintln!("[boot] volume: virtio-blk sector0 read failed ({:?})", e);
                    }
                }
            }
            Err(e) => {
                crate::kprintln!("[boot] volume: virtio-blk init failed ({:?})", e);
            }
        }
        for drive in [0xF0u8, 0xE0u8] {
            let mut device = AtaPio::with_drive(drive);
            if device.init().is_err() {
                continue;
            }
            let mut buf = [0u8; SECTOR_SIZE];
            if device.read_sector(0, &mut buf).is_err() {
                continue;
            }
            if let Ok(geometry) = crate::fs::fat::parse_bpb(&buf) {
                return Ok(Self {
                    device: AnyBlock::Ata(device),
                    geometry,
                });
            }
        }
        Err(BlockError::NotReady)
    }

    /// Buka berkas yang sudah ada. `None` jika tidak ditemukan.
    pub fn open(
        &mut self,
        path: &str,
    ) -> Result<Option<OpenFile>, BlockError> {
        let name = normalize_volume_path(path);
        if name.is_empty() {
            return Ok(None);
        }
        // Subdirectories are not supported on the FAT volume (deferred to
        // TASK-28). Paths containing a path separator fall through to the
        // writable in-memory filesystem instead.
        if name.contains('/') {
            return Ok(None);
        }
        let loc = match find_entry_location(&mut self.device, &self.geometry, &name)? {
            Some(l) => l,
            None => return Ok(None),
        };
        if loc.entry.directory {
            return Err(BlockError::NotReady);
        }
        Ok(Some(OpenFile {
            first_cluster: loc.entry.first_cluster,
            offset: 0,
            size: loc.entry.file_size,
            directory: false,
            name,
        }))
    }

    /// Buat berkas baru (atau timpa jika sudah ada).
    pub fn create(
        &mut self,
        path: &str,
    ) -> Result<OpenFile, BlockError> {
        let name = normalize_volume_path(path);
        if name.is_empty() {
            return Err(BlockError::NotReady);
        }
        // Subdirectories are not supported on the FAT volume (deferred to
        // TASK-28). Paths containing a path separator fall through to the
        // writable in-memory filesystem instead.
        if name.contains('/') {
            return Err(BlockError::NotReady);
        }
        if find_entry_location(&mut self.device, &self.geometry, &name)?.is_some() {
            return self.replace_existing(&name);
        }
        self.create_new(&name)
    }

    /// Cek apakah berkas sudah ada pada volume. Digunakan untuk deteksi
    /// collision CREATE_NEW sebelum mencoba menciptakan berkas baru.
    pub fn contains(&mut self, path: &str) -> Result<bool, BlockError> {
        let name = normalize_volume_path(path);
        if name.is_empty() || name.contains('/') {
            return Ok(false);
        }
        Ok(find_entry_location(&mut self.device, &self.geometry, &name)?.is_some())
    }

    /// Baca hingga `buffer.len()` byte dari `offset` ke `buffer`.
    pub fn read(
        &mut self,
        file: &mut OpenFile,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<usize, BlockError> {
        if file.first_cluster == 0 {
            return Ok(0);
        }
        let data = read_file(&mut self.device, &self.geometry, &dir_entry_from(file))?;
        let start = offset as usize;
        if start >= data.len() {
            return Ok(0);
        }
        let available = data.len() - start;
        let count = available.min(buffer.len());
        buffer[..count].copy_from_slice(&data[start..start + count]);
        file.offset = offset + count as u64;
        Ok(count)
    }

    /// Tulis `buffer` ke `offset`, memperpanjang berkas jika perlu.
    pub fn write(
        &mut self,
        file: &mut OpenFile,
        offset: u64,
        buffer: &[u8],
    ) -> Result<usize, BlockError> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let new_end = offset + buffer.len() as u64;
        let sector_bytes =
            (self.geometry.sectors_per_cluster as usize) * SECTOR_SIZE;
        let mut cluster = file.first_cluster;
        if cluster == 0 {
            cluster = find_free_cluster(&mut self.device, &self.geometry, 2)?;
            write_fat_entry(&mut self.device, &self.geometry, cluster, FAT_EOC)?;
            file.first_cluster = cluster;
        }

        let skip_clusters = offset / (sector_bytes as u64);
        let mut cur_cluster = cluster;
        for _ in 0..skip_clusters {
            if cur_cluster < 2 {
                break;
            }
            cur_cluster = read_fat_entry(&mut self.device, &self.geometry, cur_cluster)?;
            let eoc = if self.geometry.fat12 {
                cur_cluster >= 0xFF8
            } else {
                cur_cluster >= 0xFFF8
            };
            if eoc {
                break;
            }
        }
        // If we reached end of chain during skipping (i.e. we advanced past
        // the starting cluster), allocate a new cluster and link it to the
        // last cluster in the chain. When skip_clusters == 0 we are writing
        // from the file's first cluster which was already allocated above,
        // so there is no need to allocate another one.
        if skip_clusters > 0 && cur_cluster >= 2 {
            let next = read_fat_entry(&mut self.device, &self.geometry, cur_cluster)?;
            let eoc = if self.geometry.fat12 {
                next >= 0xFF8
            } else {
                next >= 0xFFF8
            };
            if eoc {
                cur_cluster = find_free_cluster(&mut self.device, &self.geometry, 2)?;
                write_fat_entry(&mut self.device, &self.geometry, cur_cluster, FAT_EOC)?;
            }
        }

        let mut written = 0usize;
        let mut buf_offset = 0;
        let mut cur_offset_in_cluster = offset % (sector_bytes as u64);
        let mut cc = cur_cluster;
        while buf_offset < buffer.len() {
            let sector = cluster_to_sector(&self.geometry, cc);
            let mut sector_bufs: Vec<[u8; SECTOR_SIZE]> = Vec::new();
            for _ in 0..self.geometry.sectors_per_cluster {
                sector_bufs.push([0u8; SECTOR_SIZE]);
            }
            for s in 0..self.geometry.sectors_per_cluster as u64 {
                self.device
                    .read_sector(sector + s, &mut sector_bufs[s as usize])?;
            }
            let mut cluster_buf = alloc::vec![0u8; sector_bytes];
            for (i, sb) in sector_bufs.iter().enumerate() {
                cluster_buf[i * SECTOR_SIZE..(i + 1) * SECTOR_SIZE].copy_from_slice(sb);
            }
            let start = cur_offset_in_cluster as usize;
            let take = (sector_bytes - start).min(buffer.len() - buf_offset);
            cluster_buf[start..start + take]
                .copy_from_slice(&buffer[buf_offset..buf_offset + take]);
            for s in 0..self.geometry.sectors_per_cluster as u64 {
                let mut sector_arr = [0u8; SECTOR_SIZE];
                let off = s as usize * SECTOR_SIZE;
                sector_arr.copy_from_slice(&cluster_buf[off..off + SECTOR_SIZE]);
                self.device.write_sector(sector + s, &sector_arr)?;
            }
            written += take;
            buf_offset += take;
            cur_offset_in_cluster = 0;
            if buf_offset < buffer.len() {
                let next = read_fat_entry(&mut self.device, &self.geometry, cc)?;
                let eoc = if self.geometry.fat12 {
                    next >= 0xFF8
                } else {
                    next >= 0xFFF8
                };
                if next < 2 || eoc {
                    let new_cluster =
                        find_free_cluster(&mut self.device, &self.geometry, 2)?;
                    write_fat_entry(&mut self.device, &self.geometry, cc, new_cluster)?;
                    write_fat_entry(&mut self.device, &self.geometry, new_cluster, FAT_EOC)?;
                    cc = new_cluster;
                } else {
                    cc = next;
                }
            }
        }
        // Flush data before publishing new size (avoid exposing unwritten data).
        self.device.flush()?;
        if new_end > (file.size as u64) {
            file.size = new_end as u32;
        }
        file.offset = new_end;
        self.update_dir_entry_size(file)?;
        self.device.flush()?;
        Ok(written)
    }

    /// File size in bytes.
    #[allow(dead_code)] // Retained for file-size queries in TASK-28.
    pub fn size(&self, file: &OpenFile) -> u64 {
        file.size as u64
    }

    /// Jumlah sektor pada device yang mendasari volume.
    pub fn sector_count(&self) -> u64 {
        self.device.sector_count()
    }

    // --- internal ---

    fn replace_existing(&mut self, name: &str) -> Result<OpenFile, BlockError> {
        let Some(loc) = find_entry_location(&mut self.device, &self.geometry, name)? else {
            return self.create_new(name);
        };
        // Allocate new cluster chain first; then switch dir entry in place.
        // Old cluster chain is leaked on crash (minimal limitation, no free-chain walk).
        let cluster = find_free_cluster(&mut self.device, &self.geometry, 2)?;
        write_fat_entry(&mut self.device, &self.geometry, cluster, FAT_EOC)?;
        self.device.flush()?;
        let mut buf = [0u8; SECTOR_SIZE];
        self.device.read_sector(loc.sector, &mut buf)?;
        let e = &mut buf[loc.offset..loc.offset + 32];
        e[26] = cluster as u8;
        e[27] = (cluster >> 8) as u8;
        e[20] = (cluster >> 16) as u8;
        e[21] = (cluster >> 24) as u8;
        e[28] = 0;
        e[29] = 0;
        e[30] = 0;
        e[31] = 0;
        self.device.write_sector(loc.sector, &buf)?;
        self.device.flush()?;
        Ok(OpenFile {
            first_cluster: cluster,
            offset: 0,
            size: 0,
            directory: false,
            name: name.to_string(),
        })
    }

    fn create_new(&mut self, name: &str) -> Result<OpenFile, BlockError> {
        let cluster = find_free_cluster(&mut self.device, &self.geometry, 2)?;
        write_fat_entry(&mut self.device, &self.geometry, cluster, FAT_EOC)?;
        // Persist FAT before directory entry references the new cluster.
        self.device.flush()?;

        let needs = needs_lfn(name);
        let name83 = if needs { to_83(name) } else { name.to_string() };
        let checksum = if needs {
            let mut tmp = [0u8; SECTOR_SIZE];
            write_dir_entry_83(&mut tmp, 0, &name83, 0, 0, false)?;
            lfn_checksum(&tmp)
        } else {
            0
        };

        let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
        let (parent_cluster, _) = if parts.len() > 1 {
            let parent_path = parts[..parts.len() - 1].join("/");
            let parent_loc = find_entry_location(&mut self.device, &self.geometry, &parent_path)?;
            match parent_loc {
                Some(l) if l.entry.directory => (l.entry.first_cluster, parts.last().copied().unwrap_or("")),
                _ => (0, parts.last().copied().unwrap_or("")),
            }
        } else {
            (0, parts.last().copied().unwrap_or(""))
        };

        let slot = match find_dir_slot(&mut self.device, &self.geometry, parent_cluster)? {
            Some(s) => s,
            None => return Err(BlockError::NotReady),
        };

        let mut buf = [0u8; SECTOR_SIZE];
        self.device.read_sector(slot.0, &mut buf)?;

        if needs {
            let units: Vec<u16> = name.encode_utf16().collect();
            let chunks: Vec<Vec<u16>> = units.chunks(13).map(|c| c.to_vec()).collect();
            let lfn_count = chunks.len();
            // Start writing LFN entries at slot.1 - 32 (the slot before the 8.3
            // entry), so the last LFN entry is not overwritten by the 8.3 entry.
            let mut offset = slot.1.checked_sub(32).ok_or(BlockError::NotReady)?;
            for (idx, chunk) in chunks.iter().enumerate().rev() {
                let seq = (lfn_count - idx) as u8;
                let last = idx == lfn_count - 1;
                write_lfn_entry(&mut buf, offset, seq, last, chunk, checksum)?;
                offset = offset.checked_sub(32).ok_or(BlockError::NotReady)?;
            }
        }
        write_dir_entry_83(
            &mut buf,
            slot.1,
            &name83,
            cluster,
            0,
            false,
        )?;
        self.device.write_sector(slot.0, &buf)?;
        self.device.flush()?;

        Ok(OpenFile {
            first_cluster: cluster,
            offset: 0,
            size: 0,
            directory: false,
            name: name.to_string(),
        })
    }

    /// Perbarui field ukuran entri direktori di disk.
    fn update_dir_entry_size(&mut self, file: &OpenFile) -> Result<(), BlockError> {
        let name83 = to_83(&file.name);
        let loc = match find_entry_location(&mut self.device, &self.geometry, &name83)? {
            Some(l) => l,
            None => return Ok(()),
        };
        let mut buf = [0u8; SECTOR_SIZE];
        self.device.read_sector(loc.sector, &mut buf)?;
        let entry = &mut buf[loc.offset..loc.offset + 32];
        entry[28] = file.size as u8;
        entry[29] = (file.size >> 8) as u8;
        entry[30] = (file.size >> 16) as u8;
        entry[31] = (file.size >> 24) as u8;
        self.device.write_sector(loc.sector, &buf)
    }
}

fn find_free_cluster<B: BlockDevice>(
    dev: &mut B,
    geometry: &FatGeometry,
    start: u32,
) -> Result<u32, BlockError> {
    crate::fs::fat::find_free_cluster(dev, geometry, start)
}

fn normalize_volume_path(path: &str) -> String {
    let mut normalized = String::new();
    for ch in path.chars() {
        if ch == '/' || ch == '\\' {
            normalized.push('/');
        } else {
            normalized.push(ch.to_ascii_uppercase());
        }
    }
    let prefix = "C:/SHAKILLA/";
    if let Some(rest) = normalized.strip_prefix(prefix) {
        if rest.is_empty() || rest.starts_with('/') {
            return String::new();
        }
        return rest.to_string();
    }
    if normalized.is_empty() {
        return String::new();
    }
    normalized
}

fn dir_entry_from(file: &OpenFile) -> crate::fs::fat::DirEntry {
    crate::fs::fat::DirEntry {
        name: file.name.clone(),
        directory: file.directory,
        first_cluster: file.first_cluster,
        file_size: file.size,
    }
}
