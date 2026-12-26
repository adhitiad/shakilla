//! Import directory processing: resolve thunks against already loaded modules
//! and patch the Import Address Table in place.

use alloc::vec::Vec;
use super::exports;
use super::pe::Pe;
use super::LoadedModule;
use crate::memory::paging::AddressSpace;

const IMPORT_DESCRIPTOR_SIZE: u64 = 20;
const MAX_DESCRIPTORS: usize = 512;
const MAX_THUNKS: u64 = 65_536;
const MAX_NAME_LEN: usize = 256;

fn read_cstr(space: &AddressSpace, va: u64, max: usize) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    for offset in 0..max {
        let mut byte = [0u8; 1];
        space
            .read_bytes(va + offset as u64, &mut byte)
            .map_err(|_| "imports: name is not mapped")?;
        if byte[0] == 0 {
            return Ok(out);
        }
        out.push(byte[0]);
    }
    Err("imports: name is too long")
}

fn base_name(path: &str) -> &str {
    match path.rsplit(['\\', '/']).next() {
        Some(name) => name,
        None => path,
    }
}

fn find_module<'a>(
    modules: &'a [LoadedModule],
    dll_name: &str,
) -> Option<&'a LoadedModule> {
    modules
        .iter()
        .find(|module| module.name.eq_ignore_ascii_case(dll_name))
}

fn resolve_symbol(
    space: &AddressSpace,
    module: &LoadedModule,
    thunk: u64,
    image_base: u64,
) -> Result<Option<u64>, &'static str> {
    let export = module.pe.export_dir()?;
    let export_rva = export.virtual_address;
    let export_size = export.size;
    if thunk & (1 << 63) != 0 {
        let ordinal = (thunk & 0xFFFF) as u32;
        return exports::lookup_export_by_ordinal(
            space,
            module.base,
            export_rva,
            export_size,
            ordinal,
        );
    }
    let name_va = image_base + (thunk & 0xFFFF_FFFF);
    let symbol_bytes = read_cstr(space, name_va + 2, MAX_NAME_LEN)?;
    let symbol = core::str::from_utf8(&symbol_bytes)
        .map_err(|_| "imports: symbol name is not UTF-8")?;
    exports::lookup_export(space, module.base, export_rva, export_size, symbol)
}

/// Resolve every import of the image mapped at `base`. `modules` contains the
/// modules loaded before this image (for example ntdll before kernel32).
pub fn resolve_imports(
    space: &AddressSpace,
    pe: &Pe,
    base: u64,
    modules: &[LoadedModule],
) -> Result<(), &'static str> {
    let dir = pe.import_dir()?;
    if dir.virtual_address == 0 || dir.size == 0 {
        return Ok(());
    }
    let mut descriptor_va = base + dir.virtual_address as u64;
    for _ in 0..MAX_DESCRIPTORS {
        let original_first_thunk = space
            .read_u32(descriptor_va)
            .map_err(|_| "imports: truncated descriptor")?;
        let name_rva = space
            .read_u32(descriptor_va + 0x0C)
            .map_err(|_| "imports: truncated descriptor")?;
        let first_thunk = space
            .read_u32(descriptor_va + 0x10)
            .map_err(|_| "imports: truncated descriptor")?;
        if original_first_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            return Ok(());
        }
        if name_rva == 0 || first_thunk == 0 {
            return Err("imports: malformed descriptor");
        }

        let dll_bytes = read_cstr(space, base + name_rva as u64, MAX_NAME_LEN)?;
        let dll_name = core::str::from_utf8(&dll_bytes)
            .map_err(|_| "imports: DLL name is not UTF-8")?;
        let dll_name = base_name(dll_name);

        // Validate all RVAs from the PE image lie within image bounds.
        let image_size = pe.size_of_image()? as u64;
        for rva in [name_rva, original_first_thunk, first_thunk] {
            if rva as u64 >= image_size {
                return Err("imports: RVA outside image bounds");
            }
        }
        let iat_end = (first_thunk as u64)
            .checked_add(MAX_THUNKS as u64 * 8)
            .ok_or("imports: IAT range overflow")?;
        if iat_end > image_size {
            return Err("imports: IAT range outside image bounds");
        }
        let Some(module) = find_module(modules, dll_name) else {
            crate::kprintln!("[loader] missing imported DLL: {}", dll_name);
            return Err("imports: imported DLL is not loaded");
        };

        let lookup_rva = if original_first_thunk != 0 {
            original_first_thunk
        } else {
            first_thunk
        };
        let lookup_va = base + lookup_rva as u64;
        let iat_va = base + first_thunk as u64;
        for index in 0..MAX_THUNKS {
            let thunk = space
                .read_u64(lookup_va + index * 8)
                .map_err(|_| "imports: truncated thunk table")?;
            if thunk == 0 {
                break;
            }
            let target = match resolve_symbol(space, module, thunk, base)? {
                Some(address) => address,
                None => {
                    crate::kprintln!(
                        "[loader] unresolved import from {} (thunk {:#x})",
                        dll_name,
                        thunk
                    );
                    return Err("imports: unresolved symbol");
                }
            };
            space
                .write_u64(iat_va + index * 8, target)
                .map_err(|_| "imports: failed to patch IAT")?;
            if index + 1 == MAX_THUNKS {
                return Err("imports: too many thunks");
            }
        }
        descriptor_va += IMPORT_DESCRIPTOR_SIZE;
    }
    Err("imports: too many descriptors")
}
