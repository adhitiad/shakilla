//! DOS, COFF and optional PE headers plus bounds-checked little-endian reads.

use crate::error::PeError;

/// Minimal DOS header fields the parser needs.
#[derive(Debug, Clone, Copy)]
pub struct DosHeader {
    /// File offset of the NT headers, read from `e_lfanew` at `0x3C`.
    pub e_lfanew: u32,
}

/// COFF file header.
#[derive(Debug, Clone, Copy)]
pub struct CoffHeader {
    pub machine: u16,
    pub number_of_sections: u16,
    pub size_of_optional_header: u16,
    pub characteristics: u16,
}

/// PE32 optional header (magic `0x10B`).
#[derive(Debug, Clone, Copy)]
pub struct OptionalHeader32 {
    pub magic: u16,
    pub entry_point_rva: u32,
    pub image_base: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub number_of_rva_and_sizes: u32,
}

/// PE32+ optional header (magic `0x20B`).
#[derive(Debug, Clone, Copy)]
pub struct OptionalHeader64 {
    pub magic: u16,
    pub entry_point_rva: u32,
    pub image_base: u64,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub number_of_rva_and_sizes: u32,
}

/// Optional header in either 32-bit or 64-bit form.
#[derive(Debug, Clone, Copy)]
pub enum OptionalHeader<'a> {
    Header32(OptionalHeader32),
    Header64(OptionalHeader64),
    /// Data directories referenced by the optional header.
    Directories(&'a [DataDirectory]),
}

/// One PE data-directory entry (RVA + size).
#[derive(Debug, Clone, Copy, Default)]
pub struct DataDirectory {
    pub virtual_address: u32,
    pub size: u32,
}

/// One section-table entry. The 8-byte name is kept raw; callers compare it.
#[derive(Debug, Clone, Copy)]
pub struct SectionHeader {
    pub name: [u8; 8],
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub size_of_raw_data: u32,
    pub pointer_to_raw_data: u32,
    pub characteristics: u32,
}

/// Read a little-endian `u16` with a bounds check.
pub fn read_u16(data: &[u8], offset: usize) -> Result<u16, PeError> {
    let end = offset.checked_add(2).ok_or(PeError::BufferTooShort)?;
    let bytes = data.get(offset..end).ok_or(PeError::BufferTooShort)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// Read a little-endian `u32` with a bounds check.
pub fn read_u32(data: &[u8], offset: usize) -> Result<u32, PeError> {
    let end = offset.checked_add(4).ok_or(PeError::BufferTooShort)?;
    let bytes = data.get(offset..end).ok_or(PeError::BufferTooShort)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Read a little-endian `u64` with a bounds check.
pub fn read_u64(data: &[u8], offset: usize) -> Result<u64, PeError> {
    let end = offset.checked_add(8).ok_or(PeError::BufferTooShort)?;
    let bytes = data.get(offset..end).ok_or(PeError::BufferTooShort)?;
    let mut buffer = [0u8; 8];
    buffer.copy_from_slice(bytes);
    Ok(u64::from_le_bytes(buffer))
}

impl DosHeader {
    /// Parse the DOS header from the start of `data`.
    pub fn parse(data: &[u8]) -> Result<Self, PeError> {
        if data.len() < 0x40 || &data[..2] != b"MZ" {
            return Err(PeError::InvalidDosSignature);
        }
        Ok(Self {
            e_lfanew: read_u32(data, 0x3C)?,
        })
    }
}

impl CoffHeader {
    /// Parse the COFF header that starts at `offset` (after `PE\0\0`).
    pub fn parse(data: &[u8], offset: usize) -> Result<Self, PeError> {
        Ok(Self {
            machine: read_u16(data, offset)?,
            number_of_sections: read_u16(data, offset + 2)?,
            size_of_optional_header: read_u16(data, offset + 16)?,
            characteristics: read_u16(data, offset + 18)?,
        })
    }
}

impl OptionalHeader32 {
    /// Parse a PE32 optional header.
    pub fn parse(data: &[u8], offset: usize) -> Result<Self, PeError> {
        let magic = read_u16(data, offset)?;
        if magic != 0x10B {
            return Err(PeError::UnsupportedMagic);
        }
        Ok(Self {
            magic,
            entry_point_rva: read_u32(data, offset + 16)?,
            image_base: read_u32(data, offset + 28)?,
            size_of_image: read_u32(data, offset + 56)?,
            size_of_headers: read_u32(data, offset + 60)?,
            section_alignment: read_u32(data, offset + 32)?,
            file_alignment: read_u32(data, offset + 36)?,
            number_of_rva_and_sizes: read_u32(data, offset + 92)?,
        })
    }
}

impl OptionalHeader64 {
    /// Parse a PE32+ optional header.
    pub fn parse(data: &[u8], offset: usize) -> Result<Self, PeError> {
        let magic = read_u16(data, offset)?;
        if magic != 0x20B {
            return Err(PeError::UnsupportedMagic);
        }
        Ok(Self {
            magic,
            entry_point_rva: read_u32(data, offset + 16)?,
            image_base: read_u64(data, offset + 24)?,
            size_of_image: read_u32(data, offset + 56)?,
            size_of_headers: read_u32(data, offset + 60)?,
            section_alignment: read_u32(data, offset + 32)?,
            file_alignment: read_u32(data, offset + 36)?,
            number_of_rva_and_sizes: read_u32(data, offset + 108)?,
        })
    }
}

impl SectionHeader {
    /// Size of one section header entry, in bytes.
    pub const SIZE: usize = 40;

    /// Parse one section header at `offset`.
    pub fn parse(data: &[u8], offset: usize) -> Result<Self, PeError> {
        let mut name = [0u8; 8];
        let name_bytes = data
            .get(offset..offset + 8)
            .ok_or(PeError::InvalidSectionTable)?;
        name.copy_from_slice(name_bytes);
        Ok(Self {
            name,
            virtual_size: read_u32(data, offset + 8)?,
            virtual_address: read_u32(data, offset + 12)?,
            size_of_raw_data: read_u32(data, offset + 16)?,
            pointer_to_raw_data: read_u32(data, offset + 20)?,
            characteristics: read_u32(data, offset + 36)?,
        })
    }
}
