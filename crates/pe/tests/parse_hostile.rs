// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Hostile-input tests for the `shakilla-pe` parser (TASK-04, threat model
//! T1-T8): every proper-prefix truncation must be rejected, a deterministic
//! corruption sweep must never panic, and targeted malformations must fail
//! with their specific `PeError` variant. No external fuzz dependency: the
//! sweep is the deterministic stand-in (rule 09).

mod common;

use shakilla_pe::{PeError, PeImage};

fn parse(data: &[u8]) -> Result<PeImage<'_>, PeError> {
    PeImage::parse(data)
}

fn assert_err(result: Result<PeImage<'_>, PeError>, expected: PeError) {
    match result {
        Err(error) => assert_eq!(error, expected, "wrong error variant"),
        Ok(_) => panic!("expected {expected:?}, image parsed successfully"),
    }
}

#[test]
fn every_proper_prefix_is_rejected() {
    for build in [common::build_pe32_plus, common::build_pe32] {
        let fixture = build();
        for length in 0..fixture.data.len() {
            let result = parse(&fixture.data[..length]);
            assert!(
                result.is_err(),
                "a {length}-byte prefix of a valid image must not parse"
            );
        }
    }
}

#[test]
fn byte_corruption_sweep_never_panics() {
    const MUTATIONS: [u8; 4] = [0x00, 0xFF, 0x01, 0x80];
    for build in [common::build_pe32_plus, common::build_pe32] {
        let fixture = build();
        for index in 0..fixture.data.len() {
            for mutation in MUTATIONS {
                let mut corrupted = fixture.data.clone();
                corrupted[index] = mutation;
                if let Ok(image) = parse(&corrupted) {
                    // Every accepted image must also survive the bounded
                    // overlap check and representative reads without
                    // panicking.
                    let _ = image.validate_section_overlaps();
                    let _ = image.data_directory(1);
                    let _ = image.section(0);
                    let _ = image.size_of_image();
                    let _ = image.entry_point_rva();
                }
            }
        }
    }
}

#[test]
fn rejects_bad_dos_signature() {
    let mut fixture = common::build_pe32_plus();
    fixture.data[0] = b'X';
    assert_err(parse(&fixture.data), PeError::InvalidDosSignature);
}

#[test]
fn rejects_short_dos_header() {
    let fixture = common::build_pe32_plus();
    assert_err(parse(&fixture.data[..0x10]), PeError::InvalidDosSignature);
}

#[test]
fn rejects_bad_pe_signature() {
    let mut fixture = common::build_pe32_plus();
    fixture.data[common::NT_OFFSET] = b'X';
    assert_err(parse(&fixture.data), PeError::InvalidPeSignature);
}

#[test]
fn rejects_e_lfanew_past_end_of_file() {
    let mut fixture = common::build_pe32_plus();
    common::put_u32(&mut fixture.data, common::ELFA_NEW, u32::MAX);
    assert_err(parse(&fixture.data), PeError::InvalidPeSignature);
}

#[test]
fn rejects_unsupported_machine() {
    let mut fixture = common::build_pe32_plus();
    common::put_u16(&mut fixture.data, common::COFF_OFFSET, 0xAA64);
    assert_err(parse(&fixture.data), PeError::UnsupportedMachine);
}

#[test]
fn rejects_unsupported_magic() {
    let mut fixture = common::build_pe32_plus();
    let magic_offset = fixture.opt(0);
    common::put_u16(&mut fixture.data, magic_offset, 0x10C);
    assert_err(parse(&fixture.data), PeError::UnsupportedMagic);
}

#[test]
fn rejects_section_table_past_end_of_file() {
    let mut fixture = common::build_pe32_plus();
    common::put_u16(&mut fixture.data, common::COFF_OFFSET + 16, 0x1000);
    assert_err(parse(&fixture.data), PeError::InvalidSectionTable);
}

#[test]
fn rejects_huge_section_count() {
    let mut fixture = common::build_pe32_plus();
    common::put_u16(&mut fixture.data, common::COFF_OFFSET + 2, u16::MAX);
    assert_err(parse(&fixture.data), PeError::InvalidSectionTable);
}

#[test]
fn rejects_raw_data_past_end_of_file() {
    let mut fixture = common::build_pe32_plus();
    let raw_offset = fixture.sec(0, common::SEC_POINTER_TO_RAW_DATA);
    common::put_u32(&mut fixture.data, raw_offset, 0x500);
    assert_err(parse(&fixture.data), PeError::SectionDataOutOfBounds);
}

#[test]
fn rejects_raw_pointer_arithmetic_overflow() {
    let mut fixture = common::build_pe32_plus();
    let raw_offset = fixture.sec(0, common::SEC_POINTER_TO_RAW_DATA);
    common::put_u32(&mut fixture.data, raw_offset, u32::MAX);
    assert_err(parse(&fixture.data), PeError::SectionDataOutOfBounds);
}

#[test]
fn rejects_virtual_range_past_size_of_image() {
    let mut fixture = common::build_pe32_plus();
    let va_offset = fixture.sec(1, common::SEC_VIRTUAL_ADDRESS);
    common::put_u32(&mut fixture.data, va_offset, 0x2F00);
    assert_err(parse(&fixture.data), PeError::SectionDataOutOfBounds);
}

#[test]
fn rejects_overlapping_sections() {
    let mut fixture = common::build_pe32_plus();
    // Move `.data` into `.text`'s virtual range. Both ranges stay inside
    // SizeOfImage, so only the overlap check can catch this image.
    let va_offset = fixture.sec(1, common::SEC_VIRTUAL_ADDRESS);
    common::put_u32(&mut fixture.data, va_offset, 0x1100);
    let image = match parse(&fixture.data) {
        Ok(image) => image,
        Err(error) => panic!("ranges are individually valid, parse must succeed: {error:?}"),
    };
    assert_eq!(
        image.validate_section_overlaps(),
        Err(PeError::OverlappingSections)
    );
}

#[test]
fn rejects_optional_header_too_small() {
    let mut fixture = common::build_pe32_plus();
    common::put_u16(&mut fixture.data, common::COFF_OFFSET + 16, 8);
    assert_err(parse(&fixture.data), PeError::InvalidOptionalHeader);
}

#[test]
fn rejects_pe32_optional_header_too_small() {
    let mut fixture = common::build_pe32();
    common::put_u16(&mut fixture.data, common::COFF_OFFSET + 16, 8);
    assert_err(parse(&fixture.data), PeError::InvalidOptionalHeader);
}

#[test]
fn rejects_directory_count_larger_than_header() {
    let mut fixture = common::build_pe32_plus();
    let count_offset = fixture.opt(108);
    common::put_u32(&mut fixture.data, count_offset, 100);
    assert_err(parse(&fixture.data), PeError::InvalidOptionalHeader);
}