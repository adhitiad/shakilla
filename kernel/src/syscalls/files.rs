//! Filesystem syscalls: NtCreateFile, NtQueryInformationFile.
//!
//! Supports read-only initramfs files and writable in-memory files created via
//! NtCreateFile with CREATE_ALWAYS / OPEN_ALWAYS / GENERIC_WRITE.

use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;
use alloc::string::String;
use alloc::vec::Vec;

const OBJECT_ATTRIBUTES_SIZE: usize = 0x30;
const UNICODE_STRING_SIZE: usize = 0x10;
const MAX_PATH_BYTES: usize = 512;
const IMAGE_PREFIX: &str = "C:/Shakilla/";

/// Allocate a slot in `state.volume_files` for `open_file`, reusing a freed
/// (`None`) slot when one exists so closed handles don't leak the table.
fn allocate_volume_slot(state: &mut ProcessState, open_file: crate::fs::volume::OpenFile) -> usize {
    match state.volume_files.iter().position(|slot| slot.is_none()) {
        Some(index) => {
            state.volume_files[index] = Some(open_file);
            index
        }
        None => {
            let index = state.volume_files.len();
            state.volume_files.push(Some(open_file));
            index
        }
    }
}

/// Read a NUL-terminated UTF-16 string from validated user memory.
fn read_wstr(space: &crate::memory::paging::AddressSpace, va: u64, max_units: usize) -> Result<String, i32> {
    if va == 0 || max_units == 0 || max_units > 0x10000 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let bytes = max_units * 2;
    user::check_range(space, va, bytes, false)?;
    let mut units = Vec::with_capacity(max_units);
    for index in 0..max_units {
        let unit = space
            .read_u16(va + index as u64 * 2)
            .map_err(|_| STATUS_ACCESS_VIOLATION)?;
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    let text: String = units
        .iter()
        .map(|&unit| char::from_u32(unit as u32).unwrap_or('\u{FFFD}'))
        .collect();
    Ok(text)
}

/// Map a Windows path such as `C:\Shakilla\Data\sample.txt` to an initramfs
/// name such as `Data/sample.txt`. Comparison is case-insensitive.
fn normalize_path(path: &str) -> Option<String> {
    let mut normalized = String::new();
    for ch in path.chars() {
        if ch == '/' || ch == '\\' {
            normalized.push('/');
        } else {
            normalized.push(ch.to_ascii_uppercase());
        }
    }
    let prefix = IMAGE_PREFIX.to_uppercase();
    let rest = normalized.strip_prefix(&prefix)?;
    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    Some(rest.to_ascii_lowercase())
}

/// `NtCreateFile(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PIO_STATUS_BLOCK,
///               PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG)`
///
/// Supports:
/// - Read-only initramfs files (OPEN_EXISTING, GENERIC_READ)
/// - Writable in-memory files (CREATE_ALWAYS, OPEN_ALWAYS, GENERIC_WRITE)
pub fn create_file(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle_ptr = frame.r10;
    let desired_access = frame.rdx as u32;
    let object_attributes = frame.r8;
    let iosb_ptr = frame.r9;
    let share_access = match user::stack_arg_u32(&state.space, frame, 7) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let disposition = match user::stack_arg_u32(&state.space, frame, 8) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    let read_access = desired_access & GENERIC_READ != 0;
    let write_access = desired_access & GENERIC_WRITE != 0;

    if !read_access && !write_access {
        return Outcome::Status(STATUS_ACCESS_DENIED);
    }
    if share_access & FILE_SHARE_READ == 0 && write_access {
        return Outcome::Status(STATUS_ACCESS_DENIED);
    }
    if let Err(status) = user::check_range(&state.space, handle_ptr, 8, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, iosb_ptr, 16, true) {
        return Outcome::Status(status);
    }
    if let Err(status) =
        user::check_range(&state.space, object_attributes, OBJECT_ATTRIBUTES_SIZE, false)
    {
        return Outcome::Status(status);
    }
    let name_va = match state.space.read_u64(object_attributes + 0x10) {
        Ok(value) => value,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    if name_va == 0 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    if let Err(status) =
        user::check_range(&state.space, name_va, UNICODE_STRING_SIZE, false)
    {
        return Outcome::Status(status);
    }
    let name_length = match state.space.read_u16(name_va) {
        Ok(value) => value as usize,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    let name_buffer = match state.space.read_u64(name_va + 8) {
        Ok(value) => value,
        Err(_) => return Outcome::Status(STATUS_ACCESS_VIOLATION),
    };
    if name_length == 0 || name_length > MAX_PATH_BYTES * 2 {
        return Outcome::Status(STATUS_INVALID_PARAMETER);
    }
    let path = match read_wstr(&state.space, name_buffer, name_length / 2) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };
    let fs_name = match normalize_path(&path) {
        Some(n) => n,
        None => return Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
    };

    // Try writable filesystem first (for create dispositions).
    let disposition_handled = match disposition {
        CREATE_NEW | CREATE_ALWAYS | OPEN_ALWAYS | TRUNCATE_EXISTING => {
            if !write_access {
                return Outcome::Status(STATUS_ACCESS_DENIED);
            }
            // The read-only initramfs shares the name space, so a create
            // disposition must not shadow an existing initramfs file:
            // CREATE_NEW collides like it would against a writable file,
            // and the other dispositions cannot modify or replace the
            // read-only original, so they are denied.
            if state.fs.find_file(&fs_name).is_some() {
                return Outcome::Status(if disposition == CREATE_NEW {
                    STATUS_OBJECT_NAME_COLLISION
                } else {
                    STATUS_ACCESS_DENIED
                });
            }
            // Check volume for existing file — CREATE_NEW must not silently
            // replace an existing volume file. Other dispositions fall through
            // to volume.create() which handles replace/create.
            if let Some(volume) = state.volume.as_mut() {
                if disposition == CREATE_NEW {
                    match volume.contains(&path) {
                        Ok(true) => {
                            return Outcome::Status(STATUS_OBJECT_NAME_COLLISION);
                        }
                        Ok(false) => {}
                        Err(_) => {} // fall through to volume.create
                    }
                }
            }
            // Prefer the persistent block-backed volume when available.
            // `Volume::create` normalizes the `C:\Shakilla\` prefix itself,
            // so pass the original `path`.
            if let Some(volume) = state.volume.as_mut() {
                match volume.create(&path) {
                    Ok(open_file) => {
                        let index = allocate_volume_slot(state, open_file);

                        let handle = match ht::allocate(&mut state.handles) {
                            Some(handle) => handle,
                            None => return Outcome::Status(STATUS_NO_MEMORY),
                        };
                        if !ht::set(
                            &mut state.handles,
                            handle,
                            ht::Handle::File(ht::FileObject {
                                backing: ht::FileBacking::Volume(index),
                                offset: 0,
                                // The handle honors exactly the requested
                                // access: a write-only handle cannot be read.
                                readable: read_access,
                                writable: write_access,
                            }),
                        ) {
                            // Roll back the volume file entry.
                            state.volume_files[index] = None;
                            return Outcome::Status(STATUS_NO_MEMORY);
                        }
                        if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
                            ht::remove(&mut state.handles, handle);
                            state.volume_files[index] = None;
                            return Outcome::Status(status);
                        }
                        let mut iosb = [0u8; 16];
                        iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
                        iosb[8..16].copy_from_slice(&(1u64).to_le_bytes()); // Information = created?
                        if let Err(status) = user::write_bytes(&state.space, iosb_ptr, &iosb) {
                            return Outcome::Status(status);
                        }
                        return Outcome::Status(STATUS_SUCCESS);
                    }
                    Err(_status) => {
                        // Volume create failed (e.g. disk full, path invalid);
                        // fall through to writable in-memory filesystem.
                    }
                }
            }
            // `WritableFs::create_or_open` normalizes the full Windows path
            // itself (it strips the `C:\Shakilla\` root and uppercases the
            // key), so pass the original `path` — passing the already
            // initramfs-mapped `fs_name` would strip the prefix twice and
            // reject every create disposition.
            match state.writable_fs.create_or_open(&path, disposition) {
                Ok((index, created)) => {
                    let handle = match ht::allocate(&mut state.handles) {
                        Some(handle) => handle,
                        None => return Outcome::Status(STATUS_NO_MEMORY),
                    };
                    if !ht::set(
                        &mut state.handles,
                        handle,
                        ht::Handle::File(ht::FileObject {
                            backing: ht::FileBacking::Memory(index),
                            offset: 0,
                            // The handle honors exactly the requested access:
                            // a write-only handle cannot be read (reads return
                            // STATUS_ACCESS_DENIED from NtReadFile).
                            readable: read_access,
                            writable: write_access,
                        }),
                    ) {
                        return Outcome::Status(STATUS_NO_MEMORY);
                    }
                    if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
                        // The caller never received the handle; release the
                        // table entry so the failure leaves no orphan object
                        // (TASK-05 failure-path consistency). The writable
                        // file itself stays: it is bounded and reopenable.
                        ht::remove(&mut state.handles, handle);
                        return Outcome::Status(status);
                    }
                    let mut iosb = [0u8; 16];
                    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
                    iosb[8..16].copy_from_slice(&(if created { 1u64 } else { 0u64 }).to_le_bytes()); // Information = created?
                    if let Err(status) = user::write_bytes(&state.space, iosb_ptr, &iosb) {
                        return Outcome::Status(status);
                    }
                    return Outcome::Status(STATUS_SUCCESS);
                }
                Err(status) => return Outcome::Status(status),
            }
        }
        OPEN_EXISTING => false, // fall through to volume/writable check below
        _ => return Outcome::Status(STATUS_NOT_SUPPORTED),
    };

    if !disposition_handled {
        // OPEN_EXISTING: search initramfs first, then the persistent volume,
        // then the writable in-memory filesystem.
        // Always check initramfs first: an initramfs file opened with write
        // access must be rejected (STATUS_ACCESS_DENIED), not fall through
        // to the writable layer.
        if let Some(file) = state.fs.find_file(&fs_name) {
            if write_access {
                return Outcome::Status(STATUS_ACCESS_DENIED);
            }
            let handle = match ht::allocate(&mut state.handles) {
                Some(handle) => handle,
                None => return Outcome::Status(STATUS_NO_MEMORY),
            };
            if !ht::set(
                &mut state.handles,
                handle,
                ht::Handle::File(ht::FileObject {
                    backing: ht::FileBacking::Initramfs(file),
                    offset: 0,
                    readable: true,
                    writable: false,
                }),
            ) {
                return Outcome::Status(STATUS_NO_MEMORY);
            }
            if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
                ht::remove(&mut state.handles, handle);
                return Outcome::Status(status);
            }
            let mut iosb = [0u8; 16];
            iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
            if let Err(status) = user::write_bytes(&state.space, iosb_ptr, &iosb) {
                return Outcome::Status(status);
            }
            return Outcome::Status(STATUS_SUCCESS);
        }
        // Not in initramfs: try the persistent volume.
        if let Some(volume) = state.volume.as_mut() {
            match volume.open(&path) {
                Ok(Some(open_file)) => {
                    let index = allocate_volume_slot(state, open_file);
                    let handle = match ht::allocate(&mut state.handles) {
                        Some(handle) => handle,
                        None => return Outcome::Status(STATUS_NO_MEMORY),
                    };
                    if !ht::set(
                        &mut state.handles,
                        handle,
                        ht::Handle::File(ht::FileObject {
                            backing: ht::FileBacking::Volume(index),
                            offset: 0,
                            readable: read_access,
                            writable: write_access,
                        }),
                    ) {
                        state.volume_files[index] = None;
                        return Outcome::Status(STATUS_NO_MEMORY);
                    }
                    if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
                        ht::remove(&mut state.handles, handle);
                        state.volume_files[index] = None;
                        return Outcome::Status(status);
                    }
                    let mut iosb = [0u8; 16];
                    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
                    if let Err(status) = user::write_bytes(&state.space, iosb_ptr, &iosb) {
                        return Outcome::Status(status);
                    }
                    return Outcome::Status(STATUS_SUCCESS);
                }
                Ok(None) => {} // not on volume, try writable FS below
                Err(_) => {} // volume error, try writable FS below
            }
        }
        // Try the writable in-memory filesystem.
        match state.writable_fs.create_or_open(&path, OPEN_EXISTING) {
            Ok((index, _created)) => {
                let handle = match ht::allocate(&mut state.handles) {
                    Some(handle) => handle,
                    None => return Outcome::Status(STATUS_NO_MEMORY),
                };
                if !ht::set(
                    &mut state.handles,
                    handle,
                    ht::Handle::File(ht::FileObject {
                        backing: ht::FileBacking::Memory(index),
                        offset: 0,
                        readable: read_access,
                        writable: write_access,
                    }),
                ) {
                    return Outcome::Status(STATUS_NO_MEMORY);
                }
                if let Err(status) = user::write_u64(&state.space, handle_ptr, handle as u64) {
                    ht::remove(&mut state.handles, handle);
                    return Outcome::Status(status);
                }
                let mut iosb = [0u8; 16];
                iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
                if let Err(status) = user::write_bytes(&state.space, iosb_ptr, &iosb) {
                    return Outcome::Status(status);
                }
                Outcome::Status(STATUS_SUCCESS)
            }
            Err(_) => Outcome::Status(STATUS_OBJECT_NAME_NOT_FOUND),
        }
    } else {
        // Tidak tercapai: semua arm create-disposition di atas sudah `return`;
        // `disposition_handled` selalu `false` ketika sampai ke sini.
        Outcome::Status(STATUS_NOT_SUPPORTED)
    }
}

/// `NtQueryInformationFile(HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, CLASS)`
///
/// Supports `FileStandardInformation` (class 5) and `FilePositionInformation`
/// (class 4) for both initramfs and writable files.
pub fn query_information_file(state: &mut ProcessState, frame: &SyscallFrame) -> Outcome {
    let handle = frame.r10 as usize;
    let iosb_ptr = frame.rdx;
    let buffer_ptr = frame.r8;
    let length = frame.r9 as u32 as usize;
    let class = match user::stack_arg_u32(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    let size: u64;
    let offset: u64;
    match ht::get(&state.handles, handle) {
        Some(ht::Handle::File(file)) => {
            offset = file.offset;
            size = match &file.backing {
                ht::FileBacking::Volume(index) => {
                    state.volume_files[*index]
                        .as_ref()
                        .map_or(0, |f| f.size as u64)
                }
                _ => file.size(Some(&state.writable_fs)),
            };
        }
        _ => return Outcome::Status(STATUS_INVALID_HANDLE),
    }
    let needed = if class == FILE_STANDARD_INFORMATION {
        24
    } else if class == FILE_POSITION_INFORMATION {
        8
    } else {
        return Outcome::Status(STATUS_INVALID_INFO_CLASS);
    };
    if length < needed {
        return Outcome::Status(STATUS_BUFFER_TOO_SMALL);
    }
    if let Err(status) = user::check_range(&state.space, buffer_ptr, needed, true) {
        return Outcome::Status(status);
    }
    if let Err(status) = user::check_range(&state.space, iosb_ptr, 16, true) {
        return Outcome::Status(status);
    }

    let mut out = [0u8; 24];
    if class == FILE_STANDARD_INFORMATION {
        out[0..8].copy_from_slice(&size.to_le_bytes());
        out[8..16].copy_from_slice(&size.to_le_bytes());
        out[16..20].copy_from_slice(&1u32.to_le_bytes()); // NumberOfLinks
        out[20] = 0; // DeletePending
        out[21] = 0; // Directory
    } else {
        out[0..8].copy_from_slice(&offset.to_le_bytes());
    }
    if let Err(status) = user::write_bytes(&state.space, buffer_ptr, &out[..needed]) {
        return Outcome::Status(status);
    }
    let mut iosb = [0u8; 16];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, iosb_ptr, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}
