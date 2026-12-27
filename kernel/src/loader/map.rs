//! Map a PE image's headers and sections into a process address space and set
//! final page protections from the section characteristics.

use super::pe::Pe;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::{AddressSpace, PAGE_NX, PAGE_USER, PAGE_WRITABLE};

/// User page protection flags passed to `AddressSpace::map_page`.
pub const FLAG_USER_RX: u64 = PAGE_USER;
pub const FLAG_USER_RO: u64 = PAGE_USER | PAGE_NX;
pub const FLAG_USER_RW: u64 = PAGE_USER | PAGE_WRITABLE | PAGE_NX;
/// Temporary reservation flag for step 1 of `map_image`: every page is
/// mapped writable so the kernel can copy image data through the direct
/// map. The final protection step never leaves a page writable and
/// executable (W^X gate, threat model T14).
pub const FLAG_USER_RWX: u64 = PAGE_USER | PAGE_WRITABLE;

/// Round `value` up to a multiple of `align` (must be a power of two).
pub fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}

/// Map every image page as writable, copy headers and raw section data, then
/// apply page protections derived from section flags. Pages with no section
/// (BSS tails) remain zero-filled and read-only/non-executable unless a
/// section covers them.
pub fn map_image(space: &AddressSpace, pe: &Pe, base: u64) -> Result<(), &'static str> {
    let data = pe.data();
    let size_of_image = pe.size_of_image()?;
    let size_of_headers = pe.size_of_headers()?;
    let image_size = align_up(size_of_image as u64, PAGE_SIZE);
    let page_count = (image_size / PAGE_SIZE) as usize;

    // 1. Reserve the whole image range as user-accessible writable pages so
    //    the kernel can copy data through the direct physical map.
    for index in 0..page_count {
        space
            .map_new_page(base + index as u64 * PAGE_SIZE, FLAG_USER_RWX)
            .ok_or("loader: out of memory mapping image")?;
    }

    // 2. Copy headers and raw section data.
    let header_bytes = (size_of_headers as usize)
        .min(data.len())
        .min(image_size as usize);
    space
        .write_bytes(base, &data[..header_bytes])
        .map_err(|_| "loader: failed to copy headers")?;

    let mut executable = alloc::vec![false; page_count];
    let mut writable = alloc::vec![false; page_count];

    for index in 0..pe.section_count() {
        let section = pe.section(index)?;
        let va = section.virtual_address as u64;
        let raw_offset = section.pointer_to_raw_data as usize;
        let raw_size = section.size_of_raw_data as usize;
        if raw_size > 0 {
            let end = raw_offset
                .checked_add(raw_size)
                .ok_or("loader: section offset overflow")?;
            let raw = data
                .get(raw_offset..end)
                .ok_or("loader: section raw data out of file")?;
            space
                .write_bytes(base + va, raw)
                .map_err(|_| "loader: failed to copy section")?;
        }

        let _span = align_up(
            section.virtual_size.max(section.size_of_raw_data) as u64,
            PAGE_SIZE,
        );
        // The section's virtual address may not be page-aligned; compute the
        // page range from va..va+span so partial pages at either end are
        // covered.
        let start_page = (va / PAGE_SIZE) as usize;
        let end_page = align_up(
            va + section.virtual_size.max(section.size_of_raw_data) as u64,
            PAGE_SIZE,
        ) / PAGE_SIZE;
        let _page_span = (end_page - start_page as u64) as usize;
        let is_executable = section.characteristics & 0x2000_0000 != 0;
        let is_writable = section.characteristics & 0x8000_0000 != 0;
        let end_page_usize = end_page.min(page_count as u64) as usize;
        for page in start_page..end_page_usize {
            executable[page] |= is_executable;
            writable[page] |= is_writable;
        }
    }

    // 3. Apply final protections (headers default to user read-only + NX).
    for index in 0..page_count {
        // W^X gate (threat model T14): single RWX sections are rejected at
        // parse time, but adjacent sections with unaligned virtual addresses
        // could still merge onto one page. A page that ends up both writable
        // and executable is a hard error.
        if executable[index] && writable[index] {
            return Err("loader: W^X violation: writable executable page");
        }
        let flags = if executable[index] {
            FLAG_USER_RX
        } else if writable[index] {
            FLAG_USER_RW
        } else {
            FLAG_USER_RO
        };
        space
            .protect_page(base + index as u64 * PAGE_SIZE, flags)
            .map_err(|_| "loader: failed to set page protection")?;
    }
    Ok(())
}
