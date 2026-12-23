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

/// Data-directory table base inside a PE32 optional header (fixed fields
/// occupy bytes 0..96).
const DIRECTORY_BASE_PE32: u16 = 96;
/// Data-directory table base inside a PE32+ optional header (fixed fields
/// occupy bytes 0..112; `ImageBase` is 8 bytes wide).
const DIRECTORY_BASE_PE32_PLUS: u16 = 112;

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
        // The advertised data-directory area must fit inside
        // SizeOfOptionalHeader, otherwise directory reads would run past the
        // header into the section table (threat model T4/T5).
        let size_of_image = if magic == 0x10B {
            let header = OptionalHeader32::parse(data, optional_offset)?;
            validate_directory_area(
                header.number_of_rva_and_sizes,
                coff.size_of_optional_header,
                DIRECTORY_BASE_PE32,
            )?;
            header.size_of_image
        } else {
            let header = OptionalHeader64::parse(data, optional_offset)?;
            validate_directory_area(
                header.number_of_rva_and_sizes,
                coff.size_of_optional_header,
                DIRECTORY_BASE_PE32_PLUS,
            )?;
            header.size_of_image
        };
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
        // The section table fits in the buffer, so every header read below is
        // in bounds. Validate raw-data and virtual ranges before the image is
        // ever mapped (threat model T6/T7).
        for index in 0..coff.number_of_sections {
            let offset = section_offset
                .checked_add(
                    (index as usize)
                        .checked_mul(SectionHeader::SIZE)
                        .ok_or(PeError::BufferTooShort)?,
                )
                .ok_or(PeError::BufferTooShort)?;
            let section = SectionHeader::parse(data, offset)?;
            validate_section_ranges(&section, data.len(), size_of_image)?;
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
            .checked_add(
                (index as usize)
                    .checked_mul(SectionHeader::SIZE)
                    .ok_or(PeError::BufferTooShort)?,
            )
            .ok_or(PeError::BufferTooShort)?;
        SectionHeader::parse(self.data, offset)
    }

    /// Check that no two sections overlap in virtual address space (threat
    /// model T8). Pairwise O(n²) over section-header reads: callers must
    /// bound the section count first — the kernel loader caps images at 96
    /// sections before calling this.
    pub fn validate_section_overlaps(&self) -> Result<(), PeError> {
        let count = self.coff.number_of_sections;
        for outer in 0..count {
            let first = self.section(outer)?;
            let (first_start, first_end) = section_span(&first)?;
            if first_start == first_end {
                // An empty section cannot overlap anything.
                continue;
            }
            for inner in (outer + 1)..count {
                let second = self.section(inner)?;
                let (second_start, second_end) = section_span(&second)?;
                if second_start == second_end {
                    continue;
                }
                if first_start < second_end && second_start < first_end {
                    return Err(PeError::OverlappingSections);
                }
            }
        }
        Ok(())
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
            0x10B => DIRECTORY_BASE_PE32 as usize,
            _ => DIRECTORY_BASE_PE32_PLUS as usize,
        }
        .checked_add(optional_offset)
        .ok_or(PeError::BufferTooShort)?;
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

/// The advertised data-directory area must fit inside `SizeOfOptionalHeader`
/// (threat model T4/T5); otherwise directory reads would run past the header
/// into the section table.
fn validate_directory_area(
    count: u32,
    size_of_optional_header: u16,
    directory_base: u16,
) -> Result<(), PeError> {
    let header_size = u64::from(size_of_optional_header);
    let base = u64::from(directory_base);
    if header_size < base {
        return Err(PeError::InvalidOptionalHeader);
    }
    // `count` is a u32, so `count * 8` cannot overflow u64.
    if u64::from(count) * 8 > header_size - base {
        return Err(PeError::InvalidOptionalHeader);
    }
    Ok(())
}

/// Validate one section's raw-data and virtual ranges (threat model T6/T7):
/// raw data must lie inside the file buffer and the virtual span inside
/// `SizeOfImage`.
fn validate_section_ranges(
    section: &SectionHeader,
    data_len: usize,
    size_of_image: u32,
) -> Result<(), PeError> {
    if section.size_of_raw_data > 0 {
        let end = (section.pointer_to_raw_data as usize)
            .checked_add(section.size_of_raw_data as usize)
            .ok_or(PeError::SectionDataOutOfBounds)?;
        if end > data_len {
            return Err(PeError::SectionDataOutOfBounds);
        }
    }
    let span = section.virtual_size.max(section.size_of_raw_data) as u64;
    let image_end = (section.virtual_address as u64)
        .checked_add(span)
        .ok_or(PeError::SectionDataOutOfBounds)?;
    if image_end > u64::from(size_of_image) {
        return Err(PeError::SectionDataOutOfBounds);
    }
    Ok(())
}

/// Virtual-address span of one section: start inclusive, end exclusive.
fn section_span(section: &SectionHeader) -> Result<(u64, u64), PeError> {
    let start = u64::from(section.virtual_address);
    let span = u64::from(section.virtual_size.max(section.size_of_raw_data));
    // A range overflow is a section-data bounds error, not an overlap —
    // the same classification `validate_section_ranges` uses for this
    // arithmetic. Both operands are u32, so the sum cannot overflow u64;
    // the branch stays as a defensive guard with the correct variant.
    let end = start
        .checked_add(span)
        .ok_or(PeError::SectionDataOutOfBounds)?;
    Ok((start, end))
}
