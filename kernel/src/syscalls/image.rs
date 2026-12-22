// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Image path validation for `NtCreateProcess`.
//!
//! The process-creation contract accepts a NUL-terminated UTF-16 image path
//! that names an executable inside the initramfs:
//!
//! - `\??\C:\Shakilla\Apps\child.exe`, `C:\Shakilla\Apps\child.exe`,
//!   `C:/Shakilla/Apps/child.exe`, or the initramfs-relative `Apps/child.exe`.
//! - The path is ASCII, must end in `.exe`, and must not contain empty, `.`
//!   or `..` components or colons.
//! - A `NULL` image path selects the documented default `Apps/child.exe`
//!   (used by `CreateProcessA` when `lpApplicationName` is `NULL`).

use super::user;
use crate::fs::Initramfs;
use crate::memory::paging::AddressSpace;
use alloc::string::String;
use shakilla_abi::*;

/// Maximum UTF-16 code units read from a user image path, including the
/// terminating NUL (Windows `MAX_PATH` in characters).
const MAX_PATH_UNITS: usize = 260;
const DEFAULT_IMAGE: &str = "Apps/child.exe";
const IMAGE_ROOT: &str = "SHAKILLA/";

/// Read a NUL-terminated UTF-16 path from validated user memory.
fn read_path_utf16(space: &AddressSpace, va: u64) -> Result<String, i32> {
    let mut text = String::new();
    for index in 0..MAX_PATH_UNITS {
        let unit_va = va
            .checked_add(index as u64 * 2)
            .ok_or(STATUS_ACCESS_VIOLATION)?;
        user::check_range(space, unit_va, 2, false)?;
        let unit = space
            .read_u16(unit_va)
            .map_err(|_| STATUS_ACCESS_VIOLATION)?;
        if unit == 0 {
            return Ok(text);
        }
        // Only ASCII paths name initramfs files; reject other code units.
        if unit > 0x7F {
            return Err(STATUS_INVALID_PARAMETER);
        }
        text.push(unit as u8 as char);
    }
    Err(STATUS_INVALID_PARAMETER)
}

/// Normalize a Windows/initramfs path to the lowercase relative name used by
/// `Initramfs::find`, or `None` when the path violates the contract.
fn normalize_path(raw: &str) -> Option<String> {
    let mut text = String::new();
    for ch in raw.chars() {
        if !ch.is_ascii() {
            return None;
        }
        if ch == '\\' || ch == '/' {
            text.push('/');
        } else {
            text.push(ch.to_ascii_uppercase());
        }
    }
    let mut rest = text.as_str();
    if let Some(stripped) = rest
        .strip_prefix("/??/")
        .or_else(|| rest.strip_prefix("//?/"))
    {
        rest = stripped;
    }
    // Optional drive designator `X:\`.
    if rest.len() >= 2 && rest.as_bytes()[1] == b':' {
        if !rest.as_bytes()[0].is_ascii_uppercase() {
            return None;
        }
        rest = rest.get(2..)?;
        rest = rest.strip_prefix('/')?;
    }
    if let Some(stripped) = rest.strip_prefix(IMAGE_ROOT) {
        rest = stripped;
    }
    if rest.is_empty() || rest.contains(':') {
        return None;
    }
    for component in rest.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return None;
        }
    }
    if !rest.ends_with(".EXE") {
        return None;
    }
    Some(rest.to_ascii_lowercase())
}

/// Resolve `path_ptr` (0 = default image) against `initramfs` and return the
/// normalized image name and its embedded bytes.
pub fn resolve(
    space: &AddressSpace,
    initramfs: &Initramfs,
    path_ptr: u64,
) -> Result<(String, &'static [u8]), i32> {
    let raw = if path_ptr == 0 {
        String::from(DEFAULT_IMAGE)
    } else {
        read_path_utf16(space, path_ptr)?
    };
    let name = normalize_path(&raw).ok_or(STATUS_INVALID_PARAMETER)?;
    let data = initramfs.find(&name).ok_or(STATUS_OBJECT_NAME_NOT_FOUND)?;
    Ok((name, data))
}
