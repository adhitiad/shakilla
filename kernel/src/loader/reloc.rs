//! Base relocation processing for images loaded away from their preferred base.

use super::pe::Pe;
use crate::memory::paging::AddressSpace;

const IMAGE_REL_BASED_ABSOLUTE: u16 = 0;
const IMAGE_REL_BASED_HIGHLOW: u16 = 3;
const IMAGE_REL_BASED_DIR64: u16 = 10;
const MAX_BLOCKS: usize = 4096;

/// Apply base relocations when `base` differs from the preferred image base.
pub fn apply_relocations(space: &AddressSpace, pe: &Pe, base: u64) -> Result<(), &'static str> {
    let directory = pe.reloc_dir()?;
    let image_base = pe.image_base()?;
    if base == image_base {
        return Ok(());
    }
    if directory.virtual_address == 0 || directory.size == 0 {
        return Err("reloc: image has no base relocation table");
    }
    // Validate relocation directory lies within image bounds.
    let image_size = pe.size_of_image()? as u64;
    if directory.virtual_address as u64 >= image_size
        || directory
            .virtual_address
            .checked_add(directory.size)
            .is_none_or(|end| end as u64 > image_size)
    {
        return Err("reloc: directory outside image bounds");
    }
    let delta = base.wrapping_sub(image_base);
    let dir_va = base + directory.virtual_address as u64;
    let mut offset = 0u32;

    for _ in 0..MAX_BLOCKS {
        if offset >= directory.size {
            return Ok(());
        }
        let block = dir_va + offset as u64;
        let page_rva = space
            .read_u32(block)
            .map_err(|_| "reloc: truncated block header")?;
        let block_size = space
            .read_u32(block + 4)
            .map_err(|_| "reloc: truncated block header")?;
        if block_size < 8
            || offset
                .checked_add(block_size)
                .is_none_or(|end| end > directory.size)
        {
            return Err("reloc: invalid block size");
        }
        let entries = (block_size - 8) / 2;
        for index in 0..entries {
            let entry = space
                .read_u16(block + 8 + index as u64 * 2)
                .map_err(|_| "reloc: truncated entry")?;
            let kind = entry >> 12;
            let page_offset = (entry & 0x0FFF) as u64;
            let target = base + page_rva as u64 + page_offset;
            // A relocation must point inside the image being loaded.
            let image_end = base + pe.size_of_image()? as u64;
            if target < base || target >= image_end {
                return Err("reloc: target outside image");
            }
            match kind {
                IMAGE_REL_BASED_ABSOLUTE => {}
                IMAGE_REL_BASED_DIR64 => {
                    let value = space
                        .read_u64(target)
                        .map_err(|_| "reloc: target not mapped")?;
                    space
                        .write_u64(target, value.wrapping_add(delta))
                        .map_err(|_| "reloc: failed to patch")?;
                }
                IMAGE_REL_BASED_HIGHLOW => {
                    let value = space
                        .read_u32(target)
                        .map_err(|_| "reloc: target not mapped")?;
                    let patched = (value as i64).wrapping_add(delta as i64) as u32;
                    space
                        .write_u32(target, patched)
                        .map_err(|_| "reloc: failed to patch")?;
                }
                _ => return Err("reloc: unsupported relocation type"),
            }
        }
        offset += block_size;
    }
    Err("reloc: too many blocks")
}
