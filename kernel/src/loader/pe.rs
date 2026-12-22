//! PE32+ image parsing backed by the allocation-free `shakilla-pe` crate.
//!
//! The kernel only maps x86_64 images, so this wrapper rejects anything else
//! and exposes the fields the loader needs without copying the section table.

use shakilla_pe::{headers::SectionHeader, PeError, PeImage};

pub const IMAGE_DIRECTORY_ENTRY_EXPORT: usize = 0;
pub const IMAGE_DIRECTORY_ENTRY_IMPORT: usize = 1;
pub const IMAGE_DIRECTORY_ENTRY_BASERELOC: usize = 5;

/// Data-directory indices the loader does not implement (TASK-04 threat
/// model capability matrix): load configuration, bound imports, delay-import
/// descriptors and the .NET CLI header.
const IMAGE_DIRECTORY_ENTRY_LOAD_CONFIG: usize = 10;
const IMAGE_DIRECTORY_ENTRY_BOUND_IMPORT: usize = 11;
const IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT: usize = 13;
const IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR: usize = 14;

const IMAGE_FILE_DLL: u16 = 0x2000;
const MAX_SECTIONS: u16 = 96;
const MAX_IMAGE_SIZE: u32 = 0x1000_0000; // 256 MiB

/// Section-characteristic bits marking a section executable/writable.
const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const SCN_MEM_WRITE: u32 = 0x8000_0000;

/// Unsupported capability directories; an image advertising a non-empty
/// entry for one of them is rejected before any mapping happens.
const UNSUPPORTED_DIRECTORIES: [usize; 4] = [
    IMAGE_DIRECTORY_ENTRY_LOAD_CONFIG,
    IMAGE_DIRECTORY_ENTRY_BOUND_IMPORT,
    IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT,
    IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR,
];

/// One entry of the PE data-directory table.
pub type DataDirectory = shakilla_pe::headers::DataDirectory;

/// Parsed PE32+ image headers. Section headers are read on demand.
pub struct Pe<'a> {
    image: PeImage<'a>,
}

impl<'a> Pe<'a> {
    /// Parse and validate a PE32+ x86_64 image.
    pub fn parse(data: &'a [u8]) -> Result<Self, &'static str> {
        let image = PeImage::parse(data).map_err(pe_error_message)?;
        if image.coff().machine != shakilla_pe::loader::MACHINE_AMD64 {
            return Err("pe: image is not x86_64");
        }
        if image.optional_magic().map_err(pe_error_message)? != 0x20B {
            return Err("pe: not a PE32+ image");
        }
        if image.section_alignment().map_err(pe_error_message)? != 0x1000 {
            return Err("pe: unsupported section alignment");
        }
        let file_alignment = image.file_alignment().map_err(pe_error_message)?;
        if file_alignment == 0 || file_alignment > 0x10000 {
            return Err("pe: invalid file alignment");
        }
        if image.section_count() > MAX_SECTIONS {
            return Err("pe: invalid section count");
        }
        // Section raw-data and virtual ranges are validated structurally by
        // `PeImage::parse`; overlaps are checked here once the section count
        // is bounded by the kernel cap (threat model T6-T8).
        image
            .validate_section_overlaps()
            .map_err(pe_error_message)?;
        let size_of_image = image.size_of_image().map_err(pe_error_message)?;
        if size_of_image == 0 || size_of_image > MAX_IMAGE_SIZE {
            return Err("pe: unreasonable image size");
        }
        let size_of_headers = image.size_of_headers().map_err(pe_error_message)?;
        if size_of_headers > size_of_image || size_of_headers as usize > data.len() {
            return Err("pe: invalid SizeOfHeaders");
        }
        // W^X (threat model T14): a section that is both executable and
        // writable is rejected at parse time. `map.rs` enforces the same
        // rule per page as the authoritative gate for cross-section merges.
        for index in 0..image.section_count() {
            let section = image.section(index).map_err(pe_error_message)?;
            if is_writable_executable(section.characteristics) {
                return Err("pe: writable executable section violates W^X");
            }
        }
        // The loader implements the export, import, base-relocation and TLS
        // directories only; any other capability directory advertised by the
        // image is rejected (TASK-04 threat model capability matrix).
        for directory in UNSUPPORTED_DIRECTORIES {
            let entry = image.data_directory(directory).map_err(pe_error_message)?;
            if entry.virtual_address != 0 || entry.size != 0 {
                return Err("pe: unsupported data directory");
            }
        }
        Ok(Self { image })
    }

    /// Original image bytes.
    pub fn data(&self) -> &'a [u8] {
        self.image.data()
    }

    /// True when the image is a DLL.
    pub fn is_dll(&self) -> bool {
        self.image.coff().characteristics & IMAGE_FILE_DLL != 0
    }

    /// Preferred image base.
    pub fn image_base(&self) -> Result<u64, &'static str> {
        self.image.image_base().map_err(pe_error_message)
    }

    /// Entry-point RVA.
    pub fn entry_rva(&self) -> Result<u32, &'static str> {
        self.image.entry_point_rva().map_err(pe_error_message)
    }

    /// `SizeOfImage`.
    pub fn size_of_image(&self) -> Result<u32, &'static str> {
        self.image.size_of_image().map_err(pe_error_message)
    }

    /// `SizeOfHeaders`.
    pub fn size_of_headers(&self) -> Result<u32, &'static str> {
        self.image.size_of_headers().map_err(pe_error_message)
    }

    /// Number of section headers.
    pub fn section_count(&self) -> u16 {
        self.image.section_count()
    }

    /// Read one section header by index.
    pub fn section(&self, index: u16) -> Result<SectionHeader, &'static str> {
        self.image.section(index).map_err(pe_error_message)
    }

    /// Data directory by index.
    pub fn data_directory(&self, index: usize) -> Result<DataDirectory, &'static str> {
        self.image.data_directory(index).map_err(pe_error_message)
    }

    /// Export directory.
    pub fn export_dir(&self) -> Result<DataDirectory, &'static str> {
        self.data_directory(IMAGE_DIRECTORY_ENTRY_EXPORT)
    }

    /// Import directory.
    pub fn import_dir(&self) -> Result<DataDirectory, &'static str> {
        self.data_directory(IMAGE_DIRECTORY_ENTRY_IMPORT)
    }

    /// Base-relocation directory.
    pub fn reloc_dir(&self) -> Result<DataDirectory, &'static str> {
        self.data_directory(IMAGE_DIRECTORY_ENTRY_BASERELOC)
    }

    /// TLS directory.
    pub fn tls_dir(&self) -> Result<DataDirectory, &'static str> {
        self.data_directory(shakilla_pe::loader::TLS_DIRECTORY_INDEX)
    }
}

/// True when a section-characteristics word marks the section both
/// executable and writable (W^X violation, threat model T14).
fn is_writable_executable(characteristics: u32) -> bool {
    let both = SCN_MEM_EXECUTE | SCN_MEM_WRITE;
    characteristics & both == both
}

fn pe_error_message(error: PeError) -> &'static str {
    match error {
        PeError::BufferTooShort => "pe: truncated header",
        PeError::InvalidDosSignature => "pe: missing MZ signature",
        PeError::InvalidPeSignature => "pe: missing PE signature",
        PeError::UnsupportedMachine => "pe: unsupported machine",
        PeError::UnsupportedMagic => "pe: unsupported optional header",
        PeError::InvalidSectionTable => "pe: invalid section table",
        PeError::InvalidOptionalHeader => "pe: invalid optional header",
        PeError::SectionDataOutOfBounds => "pe: section data out of bounds",
        PeError::OverlappingSections => "pe: overlapping sections",
    }
}
