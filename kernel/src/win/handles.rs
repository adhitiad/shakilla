//! Process handle table.
//!
//! Standard handles (stdin/stdout/stderr) are fixed values `0x100..0x102`.
//! Kernel-created objects (threads, files) receive handle values from
//! `0x200` upward. The table maps a handle value to the object it names.

use crate::fs::initramfs::File;
use crate::fs::writable::WritableFs;
use alloc::vec::Vec;

/// Backing store for an opened file.
pub enum FileBacking {
    /// Read-only initramfs file.
    Initramfs(File),
    /// Writable in-memory file (index into `ProcessState::writable_fs`).
    Memory(usize),
}

/// One opened file.
pub struct FileObject {
    /// Where the file data lives.
    pub backing: FileBacking,
    /// Current read/write offset.
    pub offset: u64,
    /// True when the handle was opened for reading.
    pub readable: bool,
    /// True when the handle was opened for writing.
    pub writable: bool,
}

/// A kernel synchronization event.
#[derive(Debug, Clone, Copy)]
pub struct EventObject {
    pub signaled: bool,
    pub manual_reset: bool,
}

/// Object referenced by a handle value.
pub enum Handle {
    /// Index into `ProcessState::threads`.
    Thread(usize),
    /// Index into `PROCESSES` table.
    Process(usize),
    File(FileObject),
    Event(EventObject),
    /// Index into `ProcessState::registry`.
    Registry(usize),
}

/// Maximum number of kernel-created handles per process. Every
/// `NtCreateFile`/`NtCreateEvent`/`NtCreateKey`/`NtCreateThread`/
/// `NtCreateProcess` call consumes one entry, so the cap bounds kernel heap
/// growth from a single misbehaving process (TASK-05 resource limit).
pub const MAX_HANDLES: usize = 16 * 1024;

/// Grow the handle table and return the new handle value, or `None` when
/// the table is full.
pub fn allocate(table: &mut Vec<Option<Handle>>) -> Option<usize> {
    if table.len() >= MAX_HANDLES {
        return None;
    }
    table.push(None);
    Some(0x200 + table.len() - 1)
}

/// Remove the object behind `value`, returning it when present.
pub fn remove(table: &mut [Option<Handle>], value: usize) -> Option<Handle> {
    let index = value.checked_sub(0x200)?;
    table.get_mut(index)?.take()
}

/// Borrow the object behind `value`.
pub fn get(table: &[Option<Handle>], value: usize) -> Option<&Handle> {
    let index = value.checked_sub(0x200)?;
    table.get(index)?.as_ref()
}

/// Mutably borrow the object behind `value`.
pub fn get_mut(table: &mut [Option<Handle>], value: usize) -> Option<&mut Handle> {
    let index = value.checked_sub(0x200)?;
    table.get_mut(index)?.as_mut()
}

impl FileObject {
    /// Read up to `buffer.len()` bytes at the current offset from an initramfs
    /// file.
    fn read_initramfs(&mut self, buffer: &mut [u8]) -> usize {
        if !self.readable || buffer.is_empty() {
            return 0;
        }
        let FileBacking::Initramfs(file) = &self.backing else {
            return 0;
        };
        let start = (self.offset as usize).min(file.data.len());
        let available = file.data.len() - start;
        let count = available.min(buffer.len());
        buffer[..count].copy_from_slice(&file.data[start..start + count]);
        self.offset += count as u64;
        count
    }

    /// Read up to `buffer.len()` bytes at the current offset from a writable
    /// memory file.
    pub fn read_memory(
        writable_fs: &WritableFs,
        index: usize,
        offset: u64,
        buffer: &mut [u8],
    ) -> usize {
        if buffer.is_empty() {
            return 0;
        }
        let count = writable_fs.read_at(index, offset, buffer);
        count
    }

    /// Write `buffer` at the current offset to a writable memory file.
    pub fn write_memory(
        writable_fs: &mut WritableFs,
        index: usize,
        offset: u64,
        buffer: &[u8],
    ) -> usize {
        writable_fs.write_at(index, offset, buffer)
    }

    /// Total file size in bytes.
    pub fn size(&self, writable_fs: Option<&WritableFs>) -> u64 {
        match &self.backing {
            FileBacking::Initramfs(file) => file.data.len() as u64,
            FileBacking::Memory(index) => {
                writable_fs.map(|fs| fs.size(*index)).unwrap_or(0)
            }
        }
    }
}
