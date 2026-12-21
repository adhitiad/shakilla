//! Writable in-memory filesystem layer.
//!
//! Files are stored as `Vec<u8>` in kernel heap memory. This is separate from
//! the read-only initramfs (`SHAKFS01`). Directories are implicit: a file path
//! like `C:/Shakilla/Dir/file.txt` is stored under the full normalized name,
//! and directory enumeration lists entries by splitting on `/`.

use alloc::{string::String, vec::Vec};
use core::cmp::min;
use shakilla_abi::*;

/// Maximum size of a single writable file (64 MiB).
const MAX_FILE_SIZE: usize = 64 * 1024 * 1024;
/// Maximum number of files in the writable filesystem.
const MAX_WRITABLE_FILES: usize = 4096;

/// One writable file owned by the kernel.
#[derive(Debug, Clone, Default)]
pub struct WritableFile {
    /// File contents.
    pub data: Vec<u8>,
}

/// Writable filesystem index.
#[derive(Debug, Default)]
pub struct WritableFs {
    /// Files keyed by normalized path (uppercase, forward slashes).
    files: Vec<(String, WritableFile)>,
}

impl WritableFs {
    /// Create an empty writable filesystem.
    pub fn new() -> Self {
        Self::default()
    }

    /// Normalize a Windows path to a writable-fs key.
    fn normalize(path: &str) -> Option<String> {
        let mut normalized = String::new();
        for ch in path.chars() {
            if ch == '/' || ch == '\\' {
                normalized.push('/');
            } else {
                normalized.push(ch.to_ascii_uppercase());
            }
        }
        let prefix = "C:/SHAKILLA/";
        let rest = normalized.strip_prefix(prefix)?;
        if rest.is_empty() || rest.starts_with('/') {
            return None;
        }
        Some(rest.chars().collect::<String>())
    }

    /// Find a file by normalized path.
    fn find_index(&self, name: &str) -> Option<usize> {
        self.files.iter().position(|(n, _)| n == name)
    }

    /// Find a file by normalized path (mutable).
    fn find_index_mut(&mut self, name: &str) -> Option<usize> {
        self.files.iter().position(|(n, _)| n == name)
    }

    /// Create or open a file.
    ///
    /// Returns `(index, created)` where `created` is true when a new file was
    /// created, false when an existing file was opened/truncated.
    pub fn create_or_open(
        &mut self,
        name: &str,
        disposition: u32,
    ) -> Result<(usize, bool), i32> {
        let key = Self::normalize(name).ok_or(STATUS_OBJECT_NAME_NOT_FOUND)?;

        match self.find_index(&key) {
            Some(index) => {
                // File exists.
                match disposition {
                    CREATE_NEW => return Err(STATUS_OBJECT_NAME_COLLISION),
                    OPEN_EXISTING => Ok((index, false)),
                    OPEN_ALWAYS => Ok((index, false)),
                    TRUNCATE_EXISTING => {
                        self.files[index].1.data.clear();
                        Ok((index, false))
                    }
                    CREATE_ALWAYS => {
                        self.files[index].1.data.clear();
                        Ok((index, true))
                    }
                    _ => Err(STATUS_INVALID_PARAMETER),
                }
            }
            None => {
                // File does not exist.
                match disposition {
                    CREATE_NEW | CREATE_ALWAYS | OPEN_ALWAYS => {
                        if self.files.len() >= MAX_WRITABLE_FILES {
                            return Err(STATUS_NO_MEMORY);
                        }
                        self.files.push((key.clone(), WritableFile::default()));
                        Ok((self.files.len() - 1, true))
                    }
                    OPEN_EXISTING => Err(STATUS_OBJECT_NAME_NOT_FOUND),
                    TRUNCATE_EXISTING => Err(STATUS_OBJECT_NAME_NOT_FOUND),
                    _ => Err(STATUS_INVALID_PARAMETER),
                }
            }
        }
    }

    /// Read up to `buffer.len()` bytes from `index` at `offset`.
    pub fn read_at(&self, index: usize, offset: u64, buffer: &mut [u8]) -> usize {
        if buffer.is_empty() {
            return 0;
        }
        let data = &self.files[index].1.data;
        let start = min(offset as usize, data.len());
        let available = data.len() - start;
        let count = available.min(buffer.len());
        buffer[..count].copy_from_slice(&data[start..start + count]);
        count
    }

    /// Write `buffer` to `index` at `offset`, growing the file as needed.
    pub fn write_at(&mut self, index: usize, offset: u64, buffer: &[u8]) -> usize {
        if buffer.is_empty() {
            return 0;
        }
        let data = &mut self.files[index].1.data;
        let end = min(offset as usize + buffer.len(), MAX_FILE_SIZE);
        if end > data.len() {
            data.resize(end, 0);
        }
        let write_end = min(offset as usize + buffer.len(), end);
        let count = write_end - offset as usize;
        data[offset as usize..write_end].copy_from_slice(&buffer[..count]);
        count
    }

    /// File size in bytes.
    pub fn size(&self, index: usize) -> u64 {
        self.files[index].1.data.len() as u64
    }

    /// List all file names (normalized keys).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|(n, _)| n.as_str())
    }

    /// Number of files.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// STATUS_OBJECT_NAME_COLLISION is not defined in shakilla_abi yet; add it.
pub const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035u32 as i32;
