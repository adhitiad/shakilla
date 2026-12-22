// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Shared fixture builder for the `shakilla-pe` integration tests.
//!
//! Builds minimal, valid PE32+ and PE32 images byte by byte so hostile-input
//! tests can mutate single fields deterministically. No external fixture
//! files: every byte is generated here (TASK-04 test strategy).

// Test-support code: some helpers are only used by one of the test crates
// that include this module.
#![allow(dead_code)]

/// Offset of the DOS `e_lfanew` field.
pub const ELFA_NEW: usize = 0x3C;
/// Offset of the `PE\0\0` signature in the built fixtures.
pub const NT_OFFSET: usize = 0x80;
/// Offset of the COFF header (right after the NT signature).
pub const COFF_OFFSET: usize = NT_OFFSET + 4;
/// Size of one section-table entry.
pub const SECTION_HEADER_SIZE: usize = 40;

/// Virtual address of the fixture `.text` section.
pub const TEXT_VA: u32 = 0x1000;
/// Virtual address of the fixture `.data` section.
pub const DATA_VA: u32 = 0x2000;
/// Raw offset of the fixture `.text` section data.
pub const TEXT_RAW: usize = 0x200;
/// Raw offset of the fixture `.data` section data.
pub const DATA_RAW: usize = 0x400;
/// Total length of the built fixture images.
pub const FILE_LEN: usize = 0x600;

/// Section-header field offsets used by the tests.
pub const SEC_VIRTUAL_SIZE: usize = 8;
pub const SEC_VIRTUAL_ADDRESS: usize = 12;
pub const SEC_SIZE_OF_RAW_DATA: usize = 16;
pub const SEC_POINTER_TO_RAW_DATA: usize = 20;
pub const SEC_CHARACTERISTICS: usize = 36;

/// A built fixture image plus the offsets its fields live at.
pub struct Fixture {
    /// Complete image bytes.
    pub data: Vec<u8>,
    /// Offset of the optional header.
    pub optional_offset: usize,
    /// Offset of the section table.
    pub section_offset: usize,
    /// `SizeOfOptionalHeader` value written into the COFF header.
    pub size_of_optional_header: u16,
}

impl Fixture {
    /// Offset of the optional-header field `delta` bytes into the header.
    pub fn opt(&self, delta: usize) -> usize {
        self.optional_offset + delta
    }

    /// Offset of section `index`'s field `delta` bytes into its header.
    pub fn sec(&self, index: usize, delta: usize) -> usize {
        self.section_offset + index * SECTION_HEADER_SIZE + delta
    }
}

/// Write a little-endian `u16` at `offset`.
pub fn put_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

/// Write a little-endian `u32` at `offset`.
pub fn put_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// Write a little-endian `u64` at `offset`.
pub fn put_u64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

/// Build a valid minimal PE32+ image (machine AMD64, magic `0x20B`).
pub fn build_pe32_plus() -> Fixture {
    build(false)
}

/// Build a valid minimal PE32 image (machine I386, magic `0x10B`). The
/// parser accepts it structurally; the kernel loader rejects it by policy.
pub fn build_pe32() -> Fixture {
    build(true)
}

fn build(pe32: bool) -> Fixture {
    let size_of_optional_header: u16 = if pe32 { 224 } else { 240 };
    let machine: u16 = if pe32 { 0x014C } else { 0x8664 };
    let magic: u16 = if pe32 { 0x10B } else { 0x20B };
    let image_base: u64 = if pe32 { 0x0040_0000 } else { 0x1_4000_0000 };

    let mut data = vec![0u8; FILE_LEN];

    // DOS header: "MZ" plus `e_lfanew` pointing at the NT headers.
    data[0] = b'M';
    data[1] = b'Z';
    put_u32(&mut data, ELFA_NEW, NT_OFFSET as u32);

    // NT signature and COFF header.
    data[NT_OFFSET] = b'P';
    data[NT_OFFSET + 1] = b'E';
    put_u16(&mut data, COFF_OFFSET, machine);
    put_u16(&mut data, COFF_OFFSET + 2, 2);
    put_u16(&mut data, COFF_OFFSET + 16, size_of_optional_header);
    put_u16(&mut data, COFF_OFFSET + 18, 0x0022);

    // Optional header. The 16 data directories stay zero-filled; they fit
    // exactly inside SizeOfOptionalHeader (112 + 16*8 = 240, 96 + 16*8 = 224).
    let optional_offset = COFF_OFFSET + 20;
    put_u16(&mut data, optional_offset, magic);
    put_u32(&mut data, optional_offset + 16, TEXT_VA + 0x120);
    if pe32 {
        put_u32(&mut data, optional_offset + 28, image_base as u32);
    } else {
        put_u64(&mut data, optional_offset + 24, image_base);
    }
    put_u32(&mut data, optional_offset + 32, 0x1000);
    put_u32(&mut data, optional_offset + 36, 0x200);
    put_u32(&mut data, optional_offset + 56, 0x3000);
    put_u32(&mut data, optional_offset + 60, 0x200);
    put_u32(
        &mut data,
        optional_offset + if pe32 { 92 } else { 108 },
        16,
    );

    // Section table: `.text` (code) and `.data` (initialized data).
    let section_offset = optional_offset + size_of_optional_header as usize;
    fill_section(&mut data, section_offset, 0, b".text\0\0\0", TEXT_VA, TEXT_RAW, 0x6000_0020);
    fill_section(&mut data, section_offset, 1, b".data\0\0\0", DATA_VA, DATA_RAW, 0xC000_0040);

    // Deterministic raw content so corruption sweeps see non-trivial bytes.
    for (offset, byte) in data.iter_mut().enumerate().skip(TEXT_RAW).take(DATA_RAW - TEXT_RAW) {
        *byte = (offset % 251) as u8;
    }
    for (offset, byte) in data.iter_mut().enumerate().skip(DATA_RAW) {
        *byte = (offset % 199) as u8;
    }

    Fixture {
        data,
        optional_offset,
        section_offset,
        size_of_optional_header,
    }
}

fn fill_section(
    data: &mut [u8],
    section_offset: usize,
    index: usize,
    name: &[u8; 8],
    virtual_address: u32,
    pointer_to_raw_data: usize,
    characteristics: u32,
) {
    let base = section_offset + index * SECTION_HEADER_SIZE;
    data[base..base + 8].copy_from_slice(name);
    put_u32(data, base + SEC_VIRTUAL_SIZE, 0x200);
    put_u32(data, base + SEC_VIRTUAL_ADDRESS, virtual_address);
    put_u32(data, base + SEC_SIZE_OF_RAW_DATA, 0x200);
    put_u32(data, base + SEC_POINTER_TO_RAW_DATA, pointer_to_raw_data as u32);
    put_u32(data, base + SEC_CHARACTERISTICS, characteristics);
}