//! PE32+ image loader: parse, map, relocate and resolve imports.

pub mod exports;
pub mod imports;
pub mod map;
pub mod pe;
pub mod reloc;
pub mod tls;

use alloc::string::String;
use alloc::vec::Vec;
use crate::memory::frame::PAGE_SIZE;
use crate::memory::paging::AddressSpace;
use crate::memory::vm::{align_up, VmError, VmKind, VmList, VmState};
use exports::lookup_export;
use pe::Pe;

/// Preferred virtual base must be page aligned and inside user space.
const USER_LIMIT: u64 = 0x0000_8000_0000_0000;
/// Fallback range used only when the preferred base is occupied (4..12 GiB).
const FALLBACK_START: u64 = 0x0000_0001_0000_0000;
const FALLBACK_END: u64 = 0x0000_0003_0000_0000;
const FALLBACK_STEP: u64 = 0x10000;

/// An image that has been mapped into an address space and stays registered
/// for symbol resolution of later images.
pub struct LoadedModule {
    /// Base name such as `ntdll.dll`; imports are matched against this.
    pub name: String,
    pub base: u64,
    pub pe: Pe<'static>,
}

/// Result of loading one PE image.
pub struct LoadedImage {
    pub base: u64,
    pub entry: u64,
    pub size_of_image: u32,
    pub is_dll: bool,
}

fn is_user_image_range(base: u64, size: u64) -> bool {
    (FALLBACK_START / 4..USER_LIMIT).contains(&base)
        && base.checked_add(size).is_some_and(|end| end <= USER_LIMIT)
}

fn find_free_image_base(space: &AddressSpace, vm: &VmList, size: u64) -> Option<u64> {
    let mut va = FALLBACK_START;
    while va.checked_add(size)? <= FALLBACK_END {
        if vm.overlaps(va, size).is_none() && space.is_range_free(va, size) {
            return Some(va);
        }
        va = va.checked_add(FALLBACK_STEP)?;
    }
    None
}

/// Register a loaded image's mapped range in the process VMA list so later
/// reservations cannot reuse image addresses. Interior protections are
/// per-section and stay authoritative in the page tables.
fn register_image_region(
    vm: &mut VmList,
    space: &AddressSpace,
    image: &LoadedImage,
) -> Result<(), VmError> {
    let size = align_up(image.size_of_image as u64, PAGE_SIZE).ok_or(VmError::InvalidRange)?;
    vm.register_fixed(
        space,
        image.base,
        size,
        shakilla_abi::PAGE_EXECUTE_READ,
        VmKind::Image,
        VmState::Committed,
    )
}

/// Load the two system DLLs required by every user process.
pub fn load_system_dlls(
    space: &AddressSpace,
    vm: &mut VmList,
    ntdll_data: &'static [u8],
    kernel32_data: &'static [u8],
    modules: &mut Vec<LoadedModule>,
) -> Result<(LoadedImage, LoadedImage), &'static str> {
    let ntdll = load_image(space, vm, ntdll_data, "ntdll.dll", modules)?;
    let kernel32 = load_image(space, vm, kernel32_data, "kernel32.dll", modules)?;
    Ok((ntdll, kernel32))
}

/// Load `data` into `space`, register it in `modules` and the VMA list, and
/// return its base and entry point. `name` is the module base name used for
/// import matching.
pub fn load_image(
    space: &AddressSpace,
    vm: &mut VmList,
    data: &'static [u8],
    name: &str,
    modules: &mut Vec<LoadedModule>,
) -> Result<LoadedImage, &'static str> {
    let pe = Pe::parse(data)?;
    let size_of_image = pe.size_of_image()?;
    let image_size = map::align_up(size_of_image as u64, PAGE_SIZE);

    let preferred = pe.image_base()?;
    let base = if preferred % PAGE_SIZE == 0
        && is_user_image_range(preferred, image_size)
        && vm.overlaps(preferred, image_size).is_none()
        && space.is_range_free(preferred, image_size)
    {
        preferred
    } else {
        match find_free_image_base(space, vm, image_size) {
            Some(address) => address,
            None => {
                crate::kprintln!("[loader] no free address range for {}", name);
                return Err("loader: no free address range for image");
            }
        }
    };

    if let Err(error) = map::map_image(space, &pe, base) {
        crate::kprintln!("[loader] failed to map {}: {}", name, error);
        return Err(error);
    }
    if let Err(error) = reloc::apply_relocations(space, &pe, base) {
        crate::kprintln!("[loader] relocating {} failed: {}", name, error);
        return Err(error);
    }
    if let Err(error) = imports::resolve_imports(space, &pe, base, modules) {
        crate::kprintln!("[loader] importing {} failed: {}", name, error);
        return Err(error);
    }

    let entry = base
        .checked_add(pe.entry_rva()? as u64)
        .ok_or("loader: entry RVA overflow")?;
    let is_dll = pe.is_dll();
    let image = LoadedImage {
        base,
        entry,
        size_of_image,
        is_dll,
    };
    register_image_region(vm, space, &image).map_err(|_| "loader: failed to register image VMA")?;
    modules.push(LoadedModule {
        name: String::from(name),
        base,
        pe,
    });
    Ok(image)
}

/// Resolve an exported function from an already loaded module by DLL base name
/// and symbol name. Used for runtime trampoline addresses such as
/// `ntdll.dll!RtlUserThreadStart`.
pub fn find_export(
    space: &AddressSpace,
    modules: &[LoadedModule],
    dll_name: &str,
    symbol: &str,
) -> Result<u64, &'static str> {
    let module = modules
        .iter()
        .find(|module| module.name.eq_ignore_ascii_case(dll_name))
        .ok_or("loader: module is not loaded")?;
    let export = module.pe.export_dir()?;
    let export_rva = export.virtual_address;
    let export_size = export.size;
    lookup_export(space, module.base, export_rva, export_size, symbol)?
        .ok_or("loader: export not found")
}
