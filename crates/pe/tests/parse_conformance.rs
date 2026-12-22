// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Positive-path conformance tests for the `shakilla-pe` parser (TASK-04):
//! valid minimal fixtures parse, accessors return the written values, and
//! out-of-range reads fail structurally.

mod common;

use shakilla_pe::{PeError, PeImage};

fn parse_or_panic(fixture: &common::Fixture) -> PeImage<'_> {
    match PeImage::parse(&fixture.data) {
        Ok(image) => image,
        Err(error) => panic!("valid fixture must parse: {error:?}"),
    }
}

#[test]
fn pe32_plus_minimal_fixture_parses() {
    let fixture = common::build_pe32_plus();
    let image = parse_or_panic(&fixture);

    assert_eq!(image.coff().machine, shakilla_pe::loader::MACHINE_AMD64);
    assert_eq!(image.optional_magic(), Ok(0x20B));
    assert_eq!(image.image_base(), Ok(0x1_4000_0000));
    assert_eq!(image.size_of_image(), Ok(0x3000));
    assert_eq!(image.size_of_headers(), Ok(0x200));
    assert_eq!(image.entry_point_rva(), Ok(0x1120));
    assert_eq!(image.section_alignment(), Ok(0x1000));
    assert_eq!(image.file_alignment(), Ok(0x200));
    assert_eq!(image.section_count(), 2);
    assert_eq!(image.data().len(), common::FILE_LEN);
    assert!(image.validate_section_overlaps().is_ok());

    let text = match image.section(0) {
        Ok(section) => section,
        Err(error) => panic!("section 0 must be readable: {error:?}"),
    };
    assert_eq!(&text.name, b".text\0\0\0");
    assert_eq!(text.virtual_address, common::TEXT_VA);
    assert_eq!(text.virtual_size, 0x200);
    assert_eq!(text.size_of_raw_data, 0x200);
    assert_eq!(text.pointer_to_raw_data, common::TEXT_RAW as u32);
    assert_eq!(text.characteristics, 0x6000_0020);

    let data_section = match image.section(1) {
        Ok(section) => section,
        Err(error) => panic!("section 1 must be readable: {error:?}"),
    };
    assert_eq!(&data_section.name, b".data\0\0\0");
    assert_eq!(data_section.virtual_address, common::DATA_VA);
    assert_eq!(data_section.characteristics, 0xC000_0040);
}

#[test]
fn pe32_minimal_fixture_parses() {
    let fixture = common::build_pe32();
    let image = parse_or_panic(&fixture);

    assert_eq!(image.coff().machine, shakilla_pe::loader::MACHINE_I386);
    assert_eq!(image.optional_magic(), Ok(0x10B));
    // The PE32 ImageBase is 32 bits wide and zero-extended by the parser.
    assert_eq!(image.image_base(), Ok(0x0040_0000));
    assert_eq!(image.size_of_image(), Ok(0x3000));
    assert_eq!(image.section_count(), 2);
    assert!(image.validate_section_overlaps().is_ok());
}

#[test]
fn data_directory_entries_and_defaults() {
    let mut fixture = common::build_pe32_plus();
    // Point the import directory (index 1) at a fake descriptor inside the
    // image; the parser must read it back verbatim.
    // Import directory: optional-header directory base 112 + index 1 × 8.
    let import_dir = fixture.opt(120);
    common::put_u32(&mut fixture.data, import_dir, 0x2500);
    common::put_u32(&mut fixture.data, import_dir + 4, 0x28);

    let image = parse_or_panic(&fixture);
    let import = match image.data_directory(1) {
        Ok(directory) => directory,
        Err(error) => panic!("directory 1 must be readable: {error:?}"),
    };
    assert_eq!(import.virtual_address, 0x2500);
    assert_eq!(import.size, 0x28);

    // An index beyond the advertised count returns the empty default.
    let beyond = match image.data_directory(16) {
        Ok(directory) => directory,
        Err(error) => panic!("out-of-range directory must default: {error:?}"),
    };
    assert_eq!(beyond.virtual_address, 0);
    assert_eq!(beyond.size, 0);
}

#[test]
fn section_index_out_of_range_is_rejected() {
    let fixture = common::build_pe32_plus();
    let image = parse_or_panic(&fixture);
    match image.section(2) {
        Err(PeError::InvalidSectionTable) => {}
        Err(other) => panic!("expected InvalidSectionTable, got {other:?}"),
        Ok(_) => panic!("section 2 does not exist"),
    }
}

#[test]
fn tls_directory_defaults_without_a_tls_table() {
    let fixture = common::build_pe32_plus();
    let image = parse_or_panic(&fixture);
    let tls = match image.tls_directory() {
        Ok(directory) => directory,
        Err(error) => panic!("TLS directory must default: {error:?}"),
    };
    assert_eq!(tls.virtual_address, 0);
    assert_eq!(tls.size, 0);
}