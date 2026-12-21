//! PE32+ image parsing backed by the allocation-free `shakilla-pe` crate.
//!
//! The kernel only maps x86_64 images, so this wrapper rejects anything else
//! and exposes the fields the loader needs without copying the section table.

use shakilla_pe::{headers::SectionHeader, PeError, PeImage};

pub const IMAGE_DIRECTORY_ENTRY_EXPORT: usize = 0;
pub const IMAGE_DIRECTORY_ENTRY_IMPORT: usize = 1;
pub const IMAGE_DIRECTORY_ENTRY_BASERELOC: usize = 5;

const IMAGE_FILE_DLL: u16 = 0x2000;
const MAX_SECTIONS: u16 = 96;
const MAX_IMAGE_SIZE: u32 = 0x1000_0000; // 256 MiB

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
        let size_of_image = image.size_of_image().map_err(pe_error_message)?;
        if size_of_image == 0 || size_of_image > MAX_IMAGE_SIZE {
            return Err("pe: unreasonable image size");
        }
        let size_of_headers = image.size_of_headers().map_err(pe_error_message)?;
        if size_of_headers > size_of_image || size_of_headers as usize > data.len() {
            return Err("pe: invalid SizeOfHeaders");
        }
        // Validate every section header and its raw range against the file.
        for index in 0..image.section_count() {
            let section = image.section(index).map_err(pe_error_message)?;
            if section.size_of_raw_data > 0 {
                let end = (section.pointer_to_raw_data as usize)
                    .checked_add(section.size_of_raw_data as usize)
                    .ok_or("pe: section offset overflow")?;
                if end > data.len() {
                    return Err("pe: section raw data out of file");
                }
            }
            let image_end = (section.virtual_address as u64)
                .checked_add(section.size_of_raw_data.max(section.virtual_size) as u64)
                .ok_or("pe: section address overflow")?;
            if image_end > size_of_image as u64 {
                return Err("pe: section exceeds SizeOfImage");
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

fn pe_error_message(error: PeError) -> &'static str {
    match error {
        PeError::BufferTooShort => "pe: truncated header",
        PeError::InvalidDosSignature => "pe: missing MZ signature",
        PeError::InvalidPeSignature => "pe: missing PE signature",
        PeError::UnsupportedMachine => "pe: unsupported machine",
        PeError::UnsupportedMagic => "pe: unsupported optional header",
        PeError::InvalidSectionTable => "pe: invalid section table",
    }
}
