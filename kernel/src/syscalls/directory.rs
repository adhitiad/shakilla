//! Directory enumeration: NtQueryDirectoryFile.
//!
//! Lists files in the writable in-memory filesystem. Names are returned as
//! NULL-terminated UTF-16 strings in a FILE_NAMES_INFORMATION buffer.

use super::{handles as ht, user, Outcome, ProcessState};
use crate::arch::syscall::SyscallFrame;
use shakilla_abi::*;
use alloc::string::String;
use alloc::vec::Vec;

/// `FILE_NAMES_INFORMATION` entry header (variable length).
#[repr(C)]
pub struct FileNamesInformation {
    pub next_entry_offset: u32,
    pub file_index: u32,
    pub file_name_length: u32,
    pub file_name: [u16; 1],
}

/// `NtQueryDirectoryFile(HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, BOOLEAN,
///                       PUNICODE_STRING, PVOID, ULONG, FILE_INFORMATION_CLASS,
///                       BOOLEAN)`
///
/// MVP: lists files in the writable in-memory filesystem. Only
/// `FileNamesInformation` (class 9) is supported.
pub fn query_directory_file(
    state: &mut ProcessState,
    frame: &SyscallFrame,
) -> Outcome {
    let handle = frame.r10 as usize;
    let buffer_ptr = frame.r8;
    let length = frame.r9 as usize;
    let class = match user::stack_arg_u32(&state.space, frame, 5) {
        Ok(value) => value,
        Err(status) => return Outcome::Status(status),
    };

    if class != FILE_NAMES_INFORMATION {
        return Outcome::Status(STATUS_INVALID_INFO_CLASS);
    }

    // Only writable-memory file handles support directory enumeration (the
    // root directory of the writable filesystem).
    let is_dir = match ht::get(&state.handles, handle) {
        Some(ht::Handle::File(file)) => {
            matches!(file.backing, crate::win::handles::FileBacking::Memory(_))
                && file.writable
        }
        _ => false,
    };
    if !is_dir {
        return Outcome::Status(STATUS_INVALID_HANDLE);
    }

    if length < 8 {
        return Outcome::Status(STATUS_BUFFER_TOO_SMALL);
    }
    if let Err(status) = user::check_range(&state.space, buffer_ptr, length, true) {
        return Outcome::Status(status);
    }

    // `WritableFs::names` yields the stored keys, which are already
    // relative to the `C:\Shakilla\` root (uppercase, forward slashes).
    let files: Vec<String> = state.writable_fs.names().map(String::from).collect();

    let mut written = 0usize;
    let mut offset = 0usize;
    for (i, name) in files.iter().enumerate() {
        let name_units: Vec<u16> = name.encode_utf16().collect();
        let entry_size = 8 + 4 + name_units.len() * 2; // next + index + namelen + name
        let next_offset = if i + 1 < files.len() {
            entry_size as u32
        } else {
            0
        };

        if written + entry_size > length {
            break;
        }

        // next_entry_offset
        if state
            .space
            .write_u32(buffer_ptr + offset as u64, next_offset)
            .is_err()
        {
            return Outcome::Status(STATUS_ACCESS_VIOLATION);
        }
        // file_index
        if state
            .space
            .write_u32(buffer_ptr + offset as u64 + 4, i as u32)
            .is_err()
        {
            return Outcome::Status(STATUS_ACCESS_VIOLATION);
        }
        // file_name_length
        if state
            .space
            .write_u32(buffer_ptr + offset as u64 + 8, (name_units.len() * 2) as u32)
            .is_err()
        {
            return Outcome::Status(STATUS_ACCESS_VIOLATION);
        }
        // file_name
        for (j, unit) in name_units.iter().enumerate() {
            if state
                .space
                .write_u16(buffer_ptr + offset as u64 + 12 + j as u64 * 2, *unit)
                .is_err()
            {
                return Outcome::Status(STATUS_ACCESS_VIOLATION);
            }
        }

        written += entry_size;
        offset += entry_size;
    }

    let mut iosb = [0u8; 16];
    iosb[0..4].copy_from_slice(&(STATUS_SUCCESS as u32).to_le_bytes());
    iosb[8..16].copy_from_slice(&(written as u64).to_le_bytes());
    if let Err(status) = user::write_bytes(&state.space, frame.rdx, &iosb) {
        return Outcome::Status(status);
    }
    Outcome::Status(STATUS_SUCCESS)
}
