//! Allocation-free PE image parsing.

use crate::error::PeError;
use crate::headers::{
    read_u16, read_u32, CoffHeader, DataDirectory, DosHeader, OptionalHeader32, OptionalHeader64,
    SectionHeader,
};

/// Supported COFF machine types.
pub const MACHINE_AMD64: u16 = 0x8664;
pub const MACHINE_I386: u16 = 0x014C;

/// TLS data directory index (IMAGE_DIRECTORY_ENTRY_TLS).
pub const TLS_DIRECTORY_INDEX: usize = 9;

/// Parsed PE image headers without copying the section table.
#[derive(Debug, Clone, Copy)]
pub struct PeImage<'a> {
    data: &'a [u8],
    dos: DosHeader,
    coff: CoffHeader,
    optional_header_offset: usize,
    section_offset: usize,
}

impl<'a> PeImage<'a> {
    /// Validate and parse the PE headers in `data`.
    ///
    /// The section table is not copied; [`PeImage::section`] reads each entry
    /// from the original slice on demand.
    pub fn parse(data: &'a [u8]) -> Result<Self, PeError> {
        let dos = DosHeader::parse(data)?;
        let nt_offset = dos.e_lfanew as usize;
        let signature = nt_offset
            .checked_add(4)
            .and_then(|end| data.get(nt_offset..end));
        if signature != Some(&b"PE\0\0"[..]) {
            return Err(PeError::InvalidPeSignature);
        }
        let coff_offset = nt_offset + 4;
        let coff = CoffHeader::parse(data, coff_offset)?;
        if coff.machine != MACHINE_AMD64 && coff.machine != MACHINE_I386 {
            return Err(PeError::UnsupportedMachine);
        }
        let optional_offset = coff_offset + 20;
        // Validate the optional header magic before parsing the full header.
        let magic = read_u16(data, optional_offset)?;
        if magic != 0x10B && magic != 0x20B {
            return Err(PeError::UnsupportedMagic);
        }
        if magic == 0x10B {
            OptionalHeader32::parse(data, optional_offset)?;
        } else {
            OptionalHeader64::parse(data, optional_offset)?;
        }
        let section_offset = optional_offset
            .checked_add(coff.size_of_optional_header as usize)
            .ok_or(PeError::BufferTooShort)?;
        let section_end = section_offset
            .checked_add(
                (coff.number_of_sections as usize)
                    .checked_mul(SectionHeader::SIZE)
                    .ok_or(PeError::BufferTooShort)?,
            )
            .ok_or(PeError::BufferTooShort)?;
        if section_end > data.len() {
            return Err(PeError::InvalidSectionTable);
        }

        Ok(Self {
            data,
            dos,
            coff,
            optional_header_offset: optional_offset,
            section_offset,
        })
    }

    /// Original image bytes.
    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    /// DOS header.
    pub fn dos(&self) -> DosHeader {
        self.dos
    }

    /// COFF file header.
    pub fn coff(&self) -> CoffHeader {
        self.coff
    }

    /// Number of section-table entries.
    pub fn section_count(&self) -> u16 {
        self.coff.number_of_sections
    }

    /// Read one section header by index.
    pub fn section(&self, index: u16) -> Result<SectionHeader, PeError> {
        if index >= self.coff.number_of_sections {
            return Err(PeError::InvalidSectionTable);
        }
        let offset = self
            .section_offset
            .checked_add(index as usize * SectionHeader::SIZE)
            .ok_or(PeError::BufferTooShort)?;
        SectionHeader::parse(self.data, offset)
    }

    /// Optional-header magic (`0x10B` or `0x20B`).
    pub fn optional_magic(&self) -> Result<u16, PeError> {
        read_u16(self.data, self.optional_header_offset)
    }

    /// Entry-point RVA from the optional header.
    pub fn entry_point_rva(&self) -> Result<u32, PeError> {
        match self.optional_magic()? {
            0x10B => Ok(OptionalHeader32::parse(self.data, self.optional_header_offset)?.entry_point_rva),
            _ => Ok(OptionalHeader64::parse(self.data, self.optional_header_offset)?.entry_point_rva),
        }
    }

    /// Preferred image base from the optional header.
    pub fn image_base(&self) -> Result<u64, PeError> {
        match self.optional_magic()? {
            0x10B => Ok(OptionalHeader32::parse(self.data, self.optional_header_offset)?.image_base as u64),
            _ => Ok(OptionalHeader64::parse(self.data, self.optional_header_offset)?.image_base),
        }
    }

    /// `SizeOfImage` from the optional header.
    pub fn size_of_image(&self) -> Result<u32, PeError> {
        match self.optional_magic()? {
            0x10B => Ok(OptionalHeader32::parse(self.data, self.optional_header_offset)?.size_of_image),
            _ => Ok(OptionalHeader64::parse(self.data, self.optional_header_offset)?.size_of_image),
        }
    }

    /// `SizeOfHeaders` from the optional header.
    pub fn size_of_headers(&self) -> Result<u32, PeError> {
        match self.optional_magic()? {
            0x10B => Ok(OptionalHeader32::parse(self.data, self.optional_header_offset)?.size_of_headers),
            _ => Ok(OptionalHeader64::parse(self.data, self.optional_header_offset)?.size_of_headers),
        }
    }

    /// Section alignment from the optional header.
    pub fn section_alignment(&self) -> Result<u32, PeError> {
        match self.optional_magic()? {
            0x10B => Ok(OptionalHeader32::parse(self.data, self.optional_header_offset)?.section_alignment),
            _ => Ok(OptionalHeader64::parse(self.data, self.optional_header_offset)?.section_alignment),
        }
    }

    /// File alignment from the optional header.
    pub fn file_alignment(&self) -> Result<u32, PeError> {
        match self.optional_magic()? {
            0x10B => Ok(OptionalHeader32::parse(self.data, self.optional_header_offset)?.file_alignment),
            _ => Ok(OptionalHeader64::parse(self.data, self.optional_header_offset)?.file_alignment),
        }
    }

    /// Data-directory entry by index.
    pub fn data_directory(&self, index: usize) -> Result<DataDirectory, PeError> {
        let optional_offset = self.optional_header_offset;
        let count = match self.optional_magic()? {
            0x10B => OptionalHeader32::parse(self.data, optional_offset)?.number_of_rva_and_sizes,
            _ => OptionalHeader64::parse(self.data, optional_offset)?.number_of_rva_and_sizes,
        };
        if index >= count as usize {
            return Ok(DataDirectory::default());
        }
        let base = match self.optional_magic()? {
            0x10B => optional_offset + 96,
            _ => optional_offset + 112,
        };
        let offset = base
            .checked_add(index.checked_mul(8).ok_or(PeError::BufferTooShort)?)
            .ok_or(PeError::BufferTooShort)?;
        Ok(DataDirectory {
            virtual_address: read_u32(self.data, offset)?,
            size: read_u32(self.data, offset + 4)?,
        })
    }

    /// Returns the TLS data-directory entry (index 9).
    pub fn tls_directory(&self) -> Result<DataDirectory, PeError> {
        self.data_directory(crate::loader::TLS_DIRECTORY_INDEX)
    }
}
