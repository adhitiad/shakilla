// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Minimal AML scanner for ACPI sleep-state packages.
//!
//! This is deliberately not an AML interpreter. It searches the DSDT byte
//! stream for the exact encoding of
//! `Name(_Sx_, Package() { Integer, Integer, ... })` (optional root prefix,
//! `NameOp`, four-character name, `PackageOp`), decodes the package length and
//! the first two integer elements (SLP_TYP for PM1a and PM1b), and validates
//! that both are 3-bit sleep types. False positives are possible in principle;
//! the strict pattern and the value range make them unlikely, and the first
//! valid definition per state wins.
//!
//! Limitation: only the DSDT is scanned (not SSDTs), and AML `_Sx_` objects
//! built at runtime by methods are not evaluated. Firmware that moves the
//! sleep packages into an SSDT would leave a state unenumerated, which is
//! reported honestly as `none`.

use crate::memory::frame::phys_to_virt;

const NAME_OP: u8 = 0x08;
const PACKAGE_OP: u8 = 0x12;
const ROOT_CHAR: u8 = 0x5C;
const INT_ZERO: u8 = 0x00;
const INT_ONE: u8 = 0x01;
const INT_BYTE: u8 = 0x0A;
const INT_WORD: u8 = 0x0B;
const INT_DWORD: u8 = 0x0C;

/// SLP_TYP values of one sleep state, for PM1a and PM1b.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SleepState {
    pub pm1a: u8,
    pub pm1b: u8,
}

/// SLP_TYP of at most one sleep state per ACPI state S1..S5 (index 0..4).
pub type SleepStates = [Option<SleepState>; 5];

fn read_u8(pa: u64) -> u8 {
    // SAFETY: `pa` lies inside the DSDT range validated by the caller and the
    // direct physical map is active.
    unsafe { (phys_to_virt(pa) as *const u8).read_unaligned() }
}

/// Scan `length` bytes of a DSDT starting at physical `base`.
pub fn scan_sleep_states(base: u64, length: usize) -> SleepStates {
    let mut states: SleepStates = [None; 5];
    let end = base.saturating_add(length as u64);
    let mut offset = 0usize;
    while offset + 7 <= length {
        let pa = base + offset as u64;
        if read_u8(pa) != NAME_OP {
            offset += 1;
            continue;
        }
        // Optional root prefix before the four-character name.
        let name = if read_u8(pa + 1) == ROOT_CHAR {
            pa + 2
        } else {
            pa + 1
        };
        if read_u8(name) == b'_'
            && read_u8(name + 1) == b'S'
            && (b'1'..=b'5').contains(&read_u8(name + 2))
            && read_u8(name + 3) == b'_'
            && read_u8(name + 4) == PACKAGE_OP
        {
            let index = (read_u8(name + 2) - b'1') as usize;
            if states[index].is_none() {
                if let Some(state) = parse_package(name + 5, end) {
                    states[index] = Some(state);
                }
            }
        }
        offset += 1;
    }
    states
}

/// Decode `PackageOp` payload: PkgLength, element count, then two integers.
fn parse_package(pa: u64, end: u64) -> Option<SleepState> {
    let (package_end, mut cursor) = decode_pkg_length(pa, end)?;
    let _elements = read_u8(cursor);
    cursor += 1;
    let (pm1a, next) = decode_integer(cursor, package_end)?;
    let (pm1b, _) = decode_integer(next, package_end)?;
    if pm1a > 7 || pm1b > 7 {
        return None;
    }
    Some(SleepState { pm1a, pm1b })
}

/// AML PkgLength: the encoded length includes the length field itself.
fn decode_pkg_length(pa: u64, end: u64) -> Option<(u64, u64)> {
    let lead = read_u8(pa);
    let extra = (lead >> 6) as u64;
    let length = if extra == 0 {
        (lead & 0x3F) as u64
    } else {
        let mut length = (lead & 0x0F) as u64;
        for index in 0..extra {
            length |= (read_u8(pa + 1 + index) as u64) << (4 + 8 * index);
        }
        length
    };
    let package_end = pa.checked_add(length)?;
    if package_end > end {
        return None;
    }
    Some((package_end, pa + 1 + extra))
}

/// Decode one AML integer constant, returning `(value, next offset)`.
///
/// Only the small constants used for SLP_TYP are accepted: Zero, One, byte,
/// word and dword, with word/dword rejected unless they fit a sleep type.
fn decode_integer(pa: u64, end: u64) -> Option<(u8, u64)> {
    if pa >= end {
        return None;
    }
    match read_u8(pa) {
        INT_ZERO => Some((0, pa + 1)),
        INT_ONE => Some((1, pa + 1)),
        INT_BYTE if pa + 2 <= end => Some((read_u8(pa + 1), pa + 2)),
        INT_WORD if pa + 3 <= end => {
            let value = read_u8(pa + 1) as u16 | (read_u8(pa + 2) as u16) << 8;
            if value > 7 {
                return None;
            }
            Some((value as u8, pa + 3))
        }
        INT_DWORD if pa + 5 <= end => {
            let value = read_u8(pa + 1) as u32
                | (read_u8(pa + 2) as u32) << 8
                | (read_u8(pa + 3) as u32) << 16
                | (read_u8(pa + 4) as u32) << 24;
            if value > 7 {
                return None;
            }
            Some((value as u8, pa + 5))
        }
        _ => None,
    }
}
