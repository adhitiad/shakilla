//! Export table lookup for PE32+ images mapped in a process address space.

use alloc::vec::Vec;
use crate::memory::paging::AddressSpace;

const EXPORT_DIRECTORY_SIZE: u32 = 40;
const MAX_NAME_COUNT: u32 = 65_536;
const MAX_NAME_LEN: usize = 256;

/// Read a NUL-terminated ASCII export name from mapped image memory.
fn read_name(space: &AddressSpace, va: u64, max: usize) -> Result<Vec<u8>, &'static str> {
    let mut name = Vec::new();
    for offset in 0..max {
        let mut byte = [0u8; 1];
        space
            .read_bytes(va + offset as u64, &mut byte)
            .map_err(|_| "exports: name is not mapped")?;
        if byte[0] == 0 {
            return Ok(name);
        }
        name.push(byte[0]);
    }
    Err("exports: name is too long")
}

/// Fields shared by both name and ordinal lookups.
struct Tables {
    functions_va: u64,
    names_va: u64,
    ordinals_va: u64,
    export_rva: u32,
    export_size: u32,
    base: u64,
}

fn read_tables(
    space: &AddressSpace,
    base: u64,
    export_rva: u32,
    export_size: u32,
) -> Result<Option<Tables>, &'static str> {
    if export_rva == 0 || export_size < EXPORT_DIRECTORY_SIZE {
        return Ok(None);
    }
    let dir = base + export_rva as u64;
    let functions_rva = space
        .read_u32(dir + 0x1C)
        .map_err(|_| "exports: bad directory")?;
    let names_rva = space
        .read_u32(dir + 0x20)
        .map_err(|_| "exports: bad directory")?;
    let ordinals_rva = space
        .read_u32(dir + 0x24)
        .map_err(|_| "exports: bad directory")?;
    Ok(Some(Tables {
        functions_va: base + functions_rva as u64,
        names_va: base + names_rva as u64,
        ordinals_va: base + ordinals_rva as u64,
        export_rva,
        export_size,
        base,
    }))
}

fn resolve_function(
    space: &AddressSpace,
    tables: &Tables,
    function_index: usize,
) -> Result<Option<u64>, &'static str> {
    let function_rva = space
        .read_u32(tables.functions_va + function_index as u64 * 4)
        .map_err(|_| "exports: bad function table")?;
    if function_rva == 0 {
        return Ok(None);
    }
    // A function RVA inside the export directory is a forwarder string, which
    // this milestone does not implement.
    let export_end = (tables.export_rva as u64).saturating_add(tables.export_size as u64);
    let function_rva64 = function_rva as u64;
    if function_rva64 >= tables.export_rva as u64 && function_rva64 < export_end {
        return Err("exports: forwarded exports are not supported");
    }
    Ok(Some(tables.base + function_rva as u64))
}

/// Look up an exported symbol by name. Returns `Ok(None)` if absent.
pub fn lookup_export(
    space: &AddressSpace,
    base: u64,
    export_rva: u32,
    export_size: u32,
    symbol: &str,
) -> Result<Option<u64>, &'static str> {
    let Some(tables) = read_tables(space, base, export_rva, export_size)? else {
        return Ok(None);
    };
    let dir = base + export_rva as u64;
    let number_of_names = space
        .read_u32(dir + 0x18)
        .map_err(|_| "exports: bad directory")?;
    if number_of_names > MAX_NAME_COUNT {
        return Err("exports: implausible name count");
    }
    for index in 0..number_of_names {
        let name_rva = space
            .read_u32(tables.names_va + index as u64 * 4)
            .map_err(|_| "exports: bad name table")?;
        let name = read_name(space, base + name_rva as u64, MAX_NAME_LEN)?;
        if name == symbol.as_bytes() {
            let ordinal = space
                .read_u16(tables.ordinals_va + index as u64 * 2)
                .map_err(|_| "exports: bad ordinal table")?;
            return resolve_function(space, &tables, ordinal as usize);
        }
    }
    Ok(None)
}

/// Look up an exported symbol by its export ordinal (the `Base` field plus
/// index into the function table).
pub fn lookup_export_by_ordinal(
    space: &AddressSpace,
    base: u64,
    export_rva: u32,
    export_size: u32,
    ordinal: u32,
) -> Result<Option<u64>, &'static str> {
    let Some(tables) = read_tables(space, base, export_rva, export_size)? else {
        return Ok(None);
    };
    let dir = base + export_rva as u64;
    let export_base = space
        .read_u32(dir + 0x10)
        .map_err(|_| "exports: bad directory")?;
    let function_count = space
        .read_u32(dir + 0x14)
        .map_err(|_| "exports: bad directory")?;
    if ordinal < export_base {
        return Ok(None);
    }
    let index = ordinal - export_base;
    if index >= function_count {
        return Ok(None);
    }
    resolve_function(space, &tables, index as usize)
}
