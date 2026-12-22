//! Errors returned by the PE parser.

use core::fmt;

/// Every way a PE image can fail validation or parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeError {
    /// The input is shorter than a required header or table.
    BufferTooShort,
    /// The leading `MZ` DOS signature is missing.
    InvalidDosSignature,
    /// The `PE\0\0` NT signature is missing or misplaced.
    InvalidPeSignature,
    /// The COFF machine type is not supported.
    UnsupportedMachine,
    /// The optional-header magic is not PE32 or PE32+.
    UnsupportedMagic,
    /// The section table is malformed or extends past the image.
    InvalidSectionTable,
    /// The optional header size or data-directory count is inconsistent.
    InvalidOptionalHeader,
    /// A section's raw-data or virtual range extends outside the image.
    SectionDataOutOfBounds,
    /// Two sections claim overlapping virtual-address ranges.
    OverlappingSections,
}

impl fmt::Display for PeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            PeError::BufferTooShort => "PE image buffer is too short",
            PeError::InvalidDosSignature => "missing MZ DOS signature",
            PeError::InvalidPeSignature => "missing PE signature",
            PeError::UnsupportedMachine => "unsupported COFF machine",
            PeError::UnsupportedMagic => "unsupported optional header magic",
            PeError::InvalidSectionTable => "invalid section table",
            PeError::InvalidOptionalHeader => "invalid optional header",
            PeError::SectionDataOutOfBounds => "section data out of bounds",
            PeError::OverlappingSections => "sections overlap in virtual address space",
        };
        formatter.write_str(message)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for PeError {}
