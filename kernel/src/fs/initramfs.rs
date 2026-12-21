//! Embedded initramfs produced by `xtask` and linked into the kernel.
//!
//! Archive layout (all integers little-endian):
//!   magic:  "SHAKFS01" (8 bytes)
//!   count:  u32 number of files
//!   files:  u16 name_len, name bytes (UTF-8, forward slashes),
//!           u32 data_len, data bytes
//!
//! Names are compared ASCII case-insensitively, matching Windows path rules.

use alloc::vec::Vec;

const MAGIC: &[u8; 8] = b"SHAKFS01";
const MAX_FILES: usize = 1024;
const MAX_NAME_LEN: usize = 256;

/// One file stored in the initramfs. Both slices borrow the kernel's
/// `'static` embedded archive; no per-file allocation is needed.
#[derive(Debug, Clone, Copy)]
pub struct File {
    pub name: &'static str,
    pub data: &'static [u8],
}

/// Parsed initramfs index.
#[derive(Clone)]
pub struct Initramfs {
    files: Vec<File>,
}

fn read_u16(data: &[u8], offset: &mut usize) -> Result<u16, &'static str> {
    let bytes = data
        .get(*offset..*offset + 2)
        .ok_or("initramfs: truncated u16")?;
    *offset += 2;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], offset: &mut usize) -> Result<u32, &'static str> {
    let bytes = data
        .get(*offset..*offset + 4)
        .ok_or("initramfs: truncated u32")?;
    *offset += 4;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

impl Initramfs {
    /// Parse an archive image. Validates every length before slicing.
    pub fn parse(image: &'static [u8]) -> Result<Self, &'static str> {
        if image.len() < 12 || &image[..8] != MAGIC {
            return Err("initramfs: bad magic");
        }
        let mut offset = 8;
        let count = read_u32(image, &mut offset)? as usize;
        if count > MAX_FILES {
            return Err("initramfs: too many entries");
        }
        let mut files = Vec::with_capacity(count);
        for _ in 0..count {
            let name_len = read_u16(image, &mut offset)? as usize;
            if name_len == 0 || name_len > MAX_NAME_LEN {
                return Err("initramfs: bad name length");
            }
            let name_bytes = image
                .get(offset..offset + name_len)
                .ok_or("initramfs: truncated name")?;
            offset += name_len;
            let name = core::str::from_utf8(name_bytes)
                .map_err(|_| "initramfs: name is not UTF-8")?;
            let data_len = read_u32(image, &mut offset)? as usize;
            let data = image
                .get(offset..offset + data_len)
                .ok_or("initramfs: truncated data")?;
            offset += data_len;
            files.push(File { name, data });
        }
        Ok(Self { files })
    }

    /// Find a file by path using case-insensitive ASCII comparison.
    pub fn find(&self, name: &str) -> Option<&'static [u8]> {
        self.find_file(name).map(|file| file.data)
    }

    /// Find one file entry by path.
    pub fn find_file(&self, name: &str) -> Option<File> {
        self.files
            .iter()
            .find(|file| file.name.eq_ignore_ascii_case(name))
            .copied()
    }

    /// Number of files in the archive.
    /// Exported for diagnostics; not called in normal boot flow (the kernel
    /// uses `find` directly).
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// List all file names (used for diagnostics during boot).
    /// Exported for diagnostics; not called in normal boot flow.
    #[allow(dead_code)]
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.files.iter().map(|file| file.name)
    }
}
