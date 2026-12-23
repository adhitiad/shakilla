//! Process handle table.
//!
//! Standard handles (stdin/stdout/stderr) are fixed values `0x100..0x102`.
//! Kernel-created objects (threads, files) receive handle values from
//! `0x200` upward. The table maps a handle value to the object it names.

#![allow(unused)] // Imports and enum variants for future TASK features

use crate::drivers::block::AtaPio;
use crate::fs::initramfs::File;
use crate::fs::volume::Volume;
use crate::fs::writable::WritableFs;
use alloc::vec::Vec;

/// Backing store for an opened file.
pub enum FileBacking {
    /// Read-only initramfs file.
    Initramfs(File),
    /// Writable in-memory file (index into `ProcessState::writable_fs`).
    Memory(usize),
    /// Persistent block-backed volume file (index into `ProcessState::volume_files`).
    Volume(usize),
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
    /// A thread identified by its owning process ID and thread ID. A thread
    /// handle for a child's main thread lives in the creator's table (TASK-06).
    Thread { pid: u32, tid: u32 },
    /// A process identified by PID (stable when the process table is reaped).
    Process(u32),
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
/// First kernel handle value; values below are standard handles and pseudo
/// handles.
const HANDLE_BASE: usize = 0x200;
/// Low 16 bits of a handle value hold the slot index (`0x200 + index`); the
/// high bits hold the slot generation.
const INDEX_MASK: usize = 0xFFFF;

/// One slot of a process handle table.
///
/// The slot's generation is encoded in the handle value returned by
/// `allocate`. `remove` increments the generation, so the next handle that
/// reuses the slot has a different value and every stale value fails the
/// generation check in `get`/`get_mut`/`remove` (stale-handle strategy:
/// 16-bit generation per slot, wraps only after 65536 reuses of one slot).
pub struct HandleSlot {
    object: Option<Handle>,
    generation: u16,
}

fn decode(value: usize) -> Option<(usize, u16)> {
    // Valid handles use at most 32 bits: low 16 for `0x200 + index`, bits
    // 16..31 for the generation. Any upper bit set is an invalid alias, never
    // a different view of an existing slot.
    if value >> 32 != 0 {
        return None;
    }
    let index = (value & INDEX_MASK).checked_sub(HANDLE_BASE)?;
    if index >= MAX_HANDLES {
        return None;
    }
    Some((index, (value >> 16) as u16))
}

/// Reserve a free table slot (reusing closed slots) and return the new handle
/// value, or `None` when the table is full. The caller installs the object
/// with [`set`].
pub fn allocate(table: &mut Vec<HandleSlot>) -> Option<usize> {
    let index = match table.iter().position(|slot| slot.object.is_none()) {
        Some(index) => index,
        None => {
            if table.len() >= MAX_HANDLES {
                return None;
            }
            table.push(HandleSlot {
                object: None,
                generation: 0,
            });
            table.len() - 1
        }
    };
    let generation = table[index].generation;
    Some((HANDLE_BASE + index) | ((generation as usize) << 16))
}

/// Install `object` in the slot reserved by `value`.
pub fn set(table: &mut [HandleSlot], value: usize, object: Handle) -> bool {
    let Some((index, generation)) = decode(value) else {
        return false;
    };
    let Some(slot) = table.get_mut(index) else {
        return false;
    };
    if slot.object.is_some() || slot.generation != generation {
        return false;
    }
    slot.object = Some(object);
    true
}

/// Remove the object behind `value`, returning it when the slot is live and
/// the generation matches. The slot generation advances so `value` can never
/// resolve again.
pub fn remove(table: &mut [HandleSlot], value: usize) -> Option<Handle> {
    let (index, generation) = decode(value)?;
    let slot = table.get_mut(index)?;
    if slot.generation != generation {
        return None;
    }
    let object = slot.object.take()?;
    slot.generation = slot.generation.wrapping_add(1);
    Some(object)
}

/// Borrow the object behind `value`.
pub fn get(table: &[HandleSlot], value: usize) -> Option<&Handle> {
    let (index, generation) = decode(value)?;
    let slot = table.get(index)?;
    if slot.generation != generation {
        return None;
    }
    slot.object.as_ref()
}

/// Mutably borrow the object behind `value`.
pub fn get_mut(table: &mut [HandleSlot], value: usize) -> Option<&mut Handle> {
    let (index, generation) = decode(value)?;
    let slot = table.get_mut(index)?;
    if slot.generation != generation {
        return None;
    }
    slot.object.as_mut()
}

/// Iterate over every live object in a handle table. Used by process
/// reclamation to decide whether a zombie PID is still referenced.
pub fn live(table: &[HandleSlot]) -> impl Iterator<Item = &Handle> {
    table.iter().filter_map(|slot| slot.object.as_ref())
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
            FileBacking::Volume(_index) => 0, // size resolved via volume_files in callers
        }
    }
}
