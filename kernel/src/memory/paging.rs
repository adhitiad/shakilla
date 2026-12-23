//! Four-level x86_64 paging for user processes.
//!
//! Kernel mappings (upper half and any supervisor-only entries) are shared from
//! the bootloader-created kernel PML4; user mappings live in the lower half and
//! are private to each `AddressSpace`.

use super::frame::{self, phys_to_virt, PAGE_SIZE};

mod demand;
pub use demand::{
    demand_zero_pending, map_demand_zero, resolve_demand_zero, resolve_demand_zero_current,
};

pub const PAGE_PRESENT: u64 = 1 << 0;
pub const PAGE_WRITABLE: u64 = 1 << 1;
pub const PAGE_USER: u64 = 1 << 2;
/// Page-level write-through bit. Defined for completeness; not used by current
/// paging code which only sets PAGE_NX explicitly.
#[allow(dead_code)]
pub const PAGE_PWT: u64 = 1 << 3;
/// Page-level cache-disable bit. Defined for completeness; not used by current
/// paging code.
#[allow(dead_code)]
pub const PAGE_PCD: u64 = 1 << 4;
/// Accessed bit. Defined for completeness; hardware sets automatically.
#[allow(dead_code)]
pub const PAGE_ACCESSED: u64 = 1 << 5;
/// Dirty bit. Defined for completeness; hardware sets automatically.
#[allow(dead_code)]
pub const PAGE_DIRTY: u64 = 1 << 6;
/// Page size (huge page) bit.
pub const PAGE_HUGE: u64 = 1 << 7;
/// Global bit. Defined for completeness; not used by current paging code.
#[allow(dead_code)]
pub const PAGE_GLOBAL: u64 = 1 << 8;
/// Software marker (CPU ignores it when the present bit is clear): the page is
/// committed but has no backing frame yet, so the first access must be served
/// with a zeroed page (TASK-14 demand-zero).
pub const PAGE_DEMAND_ZERO: u64 = 1 << 9;
pub const PAGE_NX: u64 = 1 << 63;
/// Physical address mask for page-table entries (52-bit physical addresses).
pub const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
/// Default flags for freshly allocated intermediate page tables.
const TABLE_FLAGS: u64 = PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;
/// Exclusive upper bound of user virtual addresses; user mappings must stay
/// below this split (PML4 slots 0..255).
pub(crate) const USER_LIMIT: u64 = 0x0000_8000_0000_0000;

#[inline]
fn index(va: u64, level: usize) -> usize {
    ((va >> (12 + 9 * level)) & 0x1FF) as usize
}

/// Free intermediate tables allocated during a failed `map_page`, in reverse
/// allocation order, clearing the parent entry before releasing each frame.
///
/// # Safety
/// Every entry in `tables[..count]` must be a private page-table frame whose
/// parent entry at `parents[i]` points to it, and no leaf was written below
/// them yet.
unsafe fn free_created_tables(
    tables: &[u64; 3],
    parents: &[(u64, usize); 3],
    count: usize,
) {
    let mut i = count;
    while i > 0 {
        i -= 1;
        let (parent, parent_index) = parents[i];
        write_entry(parent, parent_index, 0);
        let _ = frame::free_frame(tables[i]);
    }
}

/// Walk the private user page tables for `va` and return the level-1 table
/// physical address and leaf index, or `None` if any intermediate entry is
/// absent, supervisor-only or huge. Supervisor entries are shared kernel
/// mappings and must never be modified or torn down by a process.
///
/// # Safety
/// `root` must be a valid PML4 physical address and the direct map must be
/// active for all page-table reads.
unsafe fn walk_user_leaf(root: u64, va: u64) -> Option<(u64, usize)> {
    let mut table = root & ADDR_MASK;
    for level in (1..=3).rev() {
        let entry = read_entry(table, index(va, level));
        if entry & PAGE_PRESENT == 0 || entry & PAGE_USER == 0 || entry & PAGE_HUGE != 0 {
            return None;
        }
        table = entry & ADDR_MASK;
    }
    Some((table, index(va, 0)))
}

/// Effective properties of a virtual address in a given address space.
#[derive(Debug, Clone, Copy)]
pub struct PageInfo {
    pub pa: u64,
    pub writable: bool,
    pub user: bool,
    /// Executable flag. Populated by `query` but not read within the kernel;
    /// exported for potential external use.
    #[allow(dead_code)]
    pub executable: bool,
}

#[inline]
unsafe fn read_entry(table_phys: u64, idx: usize) -> u64 {
    *(phys_to_virt(table_phys) as *const u64).add(idx)
}

#[inline]
unsafe fn write_entry(table_phys: u64, idx: usize, value: u64) {
    *(phys_to_virt(table_phys) as *mut u64).add(idx) = value;
}

/// Walk the page tables of `cr3` and return the translation and effective
/// permissions of `va`, or `None` if any level is not present.
pub fn query(cr3: u64, va: u64) -> Option<PageInfo> {
    // Reject non-canonical addresses (both holes of the 48-bit canonical space).
    if (0x0000_8000_0000_0000..0xFFFF_8000_0000_0000).contains(&va) {
        return None;
    }
    let mut table = cr3 & ADDR_MASK;
    let mut writable = true;
    let mut user = true;
    let mut executable = true;

    // SAFETY: `table` always comes from a present page-table entry or CR3, and
    // the direct physical-memory map is active for all physical addresses.
    unsafe {
        for level in (1..=3).rev() {
            let entry = read_entry(table, index(va, level));
            if entry & PAGE_PRESENT == 0 {
                return None;
            }
            writable &= entry & PAGE_WRITABLE != 0;
            user &= entry & PAGE_USER != 0;
            executable &= entry & PAGE_NX == 0;
            if entry & PAGE_HUGE != 0 {
                let shift = 12 + 9 * level as u32;
                let offset_mask = (1u64 << shift) - 1;
                let pa = (entry & ADDR_MASK & !offset_mask) | (va & offset_mask);
                return Some(PageInfo { pa, writable, user, executable });
            }
            table = entry & ADDR_MASK;
        }
        let entry = read_entry(table, index(va, 0));
        if entry & PAGE_PRESENT == 0 {
            return None;
        }
        writable &= entry & PAGE_WRITABLE != 0;
        user &= entry & PAGE_USER != 0;
        executable &= entry & PAGE_NX == 0;
        Some(PageInfo {
            pa: (entry & ADDR_MASK) | (va & (PAGE_SIZE - 1)),
            writable,
            user,
            executable,
        })
    }
}

/// A process address space (root = physical address of its PML4).
#[derive(Debug, Clone, Copy)]
pub struct AddressSpace {
    pub root: u64,
}

impl AddressSpace {
    /// Create an empty user address space sharing the kernel's supervisor-only
    /// PML4 entries from `kernel_root`.
    pub fn new(kernel_root: u64) -> Option<Self> {
        let root = frame::alloc_frame()?;
        // SAFETY: `root` is a freshly allocated zeroed frame; `kernel_root` is
        // the live kernel PML4 and the direct map covers both.
        unsafe {
            let new_table = phys_to_virt(root) as *mut u64;
            let kernel_table = phys_to_virt(kernel_root & ADDR_MASK) as *const u64;
            // PML4 slot 0 is left private for user space (stack, TEB, images
            // and heap all live below 512 GiB). The bootloader also places a
            // few supervisor-only low identity mappings there; those are not
            // needed after boot and must not be shared with user processes.
            for i in 1..512 {
                let entry = *kernel_table.add(i);
                if entry & PAGE_PRESENT != 0 && entry & PAGE_USER == 0 {
                    *new_table.add(i) = entry;
                }
            }
        }
        Some(Self { root })
    }

    /// Map one 4 KiB page, allocating intermediate page tables on demand.
    ///
    /// If an intermediate allocation fails, every table allocated by this call
    /// is freed and its parent entry cleared before returning `Err`, so a
    /// failed mapping leaves no partial page-table chain behind.
    pub fn map_page(&self, va: u64, pa: u64, flags: u64) -> Result<(), ()> {
        if pa & (PAGE_SIZE - 1) != 0 {
            return Err(());
        }
        let leaf_flags = (flags & !ADDR_MASK) & !PAGE_HUGE;
        self.map_leaf(va, (pa & ADDR_MASK) | leaf_flags | PAGE_PRESENT)
    }

    /// Write a raw leaf entry, creating intermediate tables on demand with the
    /// same rollback as [`AddressSpace::map_page`]. Shared by present mappings
    /// and demand-zero markers.
    pub(crate) fn map_leaf(&self, va: u64, value: u64) -> Result<(), ()> {
        if va & (PAGE_SIZE - 1) != 0 || va >= USER_LIMIT {
            return Err(());
        }
        // SAFETY: All page-table frames are owned by this address space and the
        // direct map makes every physical frame accessible.
        unsafe {
            let mut table = self.root;
            let mut created_tables = [0u64; 3];
            let mut created_parents = [(0u64, 0usize); 3];
            let mut created_count = 0usize;
            for level in (1..=3).rev() {
                let idx = index(va, level);
                let entry = read_entry(table, idx);
                let next = if entry & PAGE_PRESENT != 0 {
                    // Shared supervisor entries (kernel image, direct map)
                    // are never writable as user page tables; refuse to walk
                    // through them instead of corrupting a shared frame.
                    if entry & PAGE_USER == 0 || entry & PAGE_HUGE != 0 {
                        free_created_tables(&created_tables, &created_parents, created_count);
                        return Err(());
                    }
                    entry & ADDR_MASK
                } else {
                    let Some(frame) = frame::alloc_frame() else {
                        free_created_tables(&created_tables, &created_parents, created_count);
                        return Err(());
                    };
                    write_entry(table, idx, frame | TABLE_FLAGS);
                    created_parents[created_count] = (table, idx);
                    created_tables[created_count] = frame;
                    created_count += 1;
                    frame
                };
                table = next;
            }
            write_entry(table, index(va, 0), value);
        }
        self.invalidate(va);
        Ok(())
    }

    /// Invalidate the local TLB entry for `va` when this address space is the
    /// one loaded in CR3. Remote CPUs are not targeted: a process address
    /// space is mutated only by its owning CPU or while it is not loaded
    /// anywhere (see docs/internal/processing/task-14-phase-e-tlb-contract.md).
    fn invalidate(&self, va: u64) {
        if self.root == crate::arch::read_cr3() & ADDR_MASK {
            crate::arch::invlpg(va);
        }
    }

    /// Allocate a zeroed frame and map it at `va`.
    pub fn map_new_page(&self, va: u64, flags: u64) -> Option<u64> {
        let pa = frame::alloc_frame()?;
        if self.map_page(va, pa, flags).is_err() {
            // SAFETY: `pa` was freshly allocated above and `map_page` rolled
            // back its own intermediate tables, so the frame is unreachable.
            unsafe {
                let _ = frame::free_frame(pa);
            }
            return None;
        }
        Some(pa)
    }

    /// Translate `va` in this address space.
    pub fn translate(&self, va: u64) -> Option<u64> {
        query(self.root, va).map(|info| info.pa)
    }

    /// True if no page in `[va, va + size)` is mapped.
    pub fn is_range_free(&self, va: u64, size: u64) -> bool {
        let mut page = va & !(PAGE_SIZE - 1);
        let end = va.saturating_add(size);
        while page < end {
            if query(self.root, page).is_some() {
                return false;
            }
            page = page.saturating_add(PAGE_SIZE);
        }
        true
    }

    /// Find a free range of `size` bytes in `[start, end)` trying addresses in
    /// increments of `step`.
    pub fn find_free_region(
        &self,
        start: u64,
        end: u64,
        size: u64,
        step: u64,
    ) -> Option<u64> {
        if size == 0 || step == 0 {
            return None;
        }
        let mut va = start;
        while va.checked_add(size)? <= end {
            if self.is_range_free(va, size) {
                return Some(va);
            }
            va = va.checked_add(step)?;
        }
        None
    }

    /// Change the protection flags of an already mapped leaf page in this
    /// address space. Shared supervisor mappings and huge entries are refused.
    pub fn protect_page(&self, va: u64, flags: u64) -> Result<(), ()> {
        if va & (PAGE_SIZE - 1) != 0 || va >= USER_LIMIT {
            return Err(());
        }
        // SAFETY: Page-table frames belong to this address space and the
        // direct map makes every table writable. `walk_user_leaf` rejects
        // shared supervisor mappings before any entry is modified.
        unsafe {
            let (table, idx) = walk_user_leaf(self.root, va).ok_or(())?;
            let entry = read_entry(table, idx);
            let leaf_flags = (flags & !ADDR_MASK) & !PAGE_HUGE;
            if entry & PAGE_PRESENT == 0 {
                // Reprogram an unresolved demand-zero marker without
                // materializing it.
                if entry & PAGE_DEMAND_ZERO != 0 {
                    write_entry(table, idx, leaf_flags | PAGE_DEMAND_ZERO);
                    return Ok(());
                }
                return Err(());
            }
            write_entry(table, idx, (entry & ADDR_MASK) | leaf_flags | PAGE_PRESENT);
        }
        self.invalidate(va);
        Ok(())
    }

    /// Unmap one owned 4 KiB leaf page and return the physical frame it
    /// referenced. Leaves without `PAGE_USER` (`PAGE_NOACCESS`) are still owned
    /// by the process and are unmapped; shared supervisor mappings return
    /// `None` without touching any entry. Intermediate tables that become
    /// empty are released back to the frame allocator.
    pub fn unmap_page(&self, va: u64) -> Option<u64> {
        if va & (PAGE_SIZE - 1) != 0 || va >= USER_LIMIT {
            return None;
        }
        // SAFETY: Same invariants as `protect_page`.
        let frame = unsafe {
            let (table, idx) = walk_user_leaf(self.root, va)?;
            let entry = read_entry(table, idx);
            // An unresolved demand-zero marker is still owned: clear it so
            // decommit/release really forget the range.
            if entry & PAGE_PRESENT == 0 && entry & PAGE_DEMAND_ZERO == 0 {
                return None;
            }
            write_entry(table, idx, 0);
            if entry & PAGE_PRESENT == 0 {
                None
            } else {
                Some(entry & ADDR_MASK)
            }
        };
        self.invalidate(va);
        // SAFETY: the leaf at `va` was just cleared and only private user
        // tables reachable through user entries are reclaimed.
        unsafe {
            self.reclaim_empty_tables(va);
        }
        frame
    }

    /// Free intermediate tables left empty by clearing `va`'s leaf.
    ///
    /// Walks PML4 to PT through user-accessible entries only (a shared
    /// supervisor table is never touched) and frees bottom-up while every
    /// entry of a table is zero. Demand-zero markers count as entries, so a
    /// table holding them is not reclaimed.
    ///
    /// # Safety
    /// `va`'s leaf entry must have just been cleared in this address space and
    /// the direct map must be active.
    unsafe fn reclaim_empty_tables(&self, va: u64) {
        let mut parents = [(0u64, 0usize); 3];
        let mut tables = [0u64; 3];
        let mut table = self.root & ADDR_MASK;
        for level in (1..=3).rev() {
            let idx = index(va, level);
            let entry = read_entry(table, idx);
            if entry & PAGE_PRESENT == 0 || entry & PAGE_USER == 0 || entry & PAGE_HUGE != 0 {
                return;
            }
            parents[3 - level] = (table, idx);
            tables[3 - level] = entry & ADDR_MASK;
            table = entry & ADDR_MASK;
        }
        // tables = [PDPT, PD, PT]; parents = [PML4 entry, PDPT entry, PD entry].
        for level in (0..3).rev() {
            let child = tables[level];
            let empty = (0..512).all(|idx| read_entry(child, idx) == 0);
            if !empty {
                break;
            }
            let (parent, parent_idx) = parents[level];
            write_entry(parent, parent_idx, 0);
            let _ = frame::free_frame(child);
        }
    }

    /// Copy `data` into this address space at `va`, crossing page boundaries.
    /// Goes through the direct physical map, so target page permissions do not
    /// restrict the kernel-side write.
    pub fn write_bytes(&self, va: u64, mut data: &[u8]) -> Result<(), ()> {
        let mut cursor = va;
        while !data.is_empty() {
            let pa = self.translate(cursor).ok_or(())?;
            let page_offset = (cursor & (PAGE_SIZE - 1)) as usize;
            let chunk = data.len().min(PAGE_SIZE as usize - page_offset);
            // SAFETY: `pa` is a mapped frame in this address space; the direct
            // map makes it writable from the kernel.
            unsafe {
                core::ptr::copy_nonoverlapping(data.as_ptr(), phys_to_virt(pa) as *mut u8, chunk);
            }
            data = &data[chunk..];
            cursor += chunk as u64;
        }
        Ok(())
    }

    /// Copy bytes out of this address space into `out`.
    pub fn read_bytes(&self, va: u64, out: &mut [u8]) -> Result<(), ()> {
        let mut cursor = va;
        let mut done = 0usize;
        while done < out.len() {
            let pa = self.translate(cursor).ok_or(())?;
            let page_offset = (cursor & (PAGE_SIZE - 1)) as usize;
            let chunk = (out.len() - done).min(PAGE_SIZE as usize - page_offset);
            // SAFETY: `pa` points to a mapped kernel-readable frame via direct map.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    phys_to_virt(pa) as *const u8,
                    out.as_mut_ptr().add(done),
                    chunk,
                );
            }
            done += chunk;
            cursor += chunk as u64;
        }
        Ok(())
    }

    pub fn write_u16(&self, va: u64, value: u16) -> Result<(), ()> {
        self.write_bytes(va, &value.to_le_bytes())
    }

    pub fn write_u32(&self, va: u64, value: u32) -> Result<(), ()> {
        self.write_bytes(va, &value.to_le_bytes())
    }

    pub fn write_u64(&self, va: u64, value: u64) -> Result<(), ()> {
        self.write_bytes(va, &value.to_le_bytes())
    }

    pub fn read_u16(&self, va: u64) -> Result<u16, ()> {
        let mut buf = [0u8; 2];
        self.read_bytes(va, &mut buf)?;
        Ok(u16::from_le_bytes(buf))
    }

    pub fn read_u32(&self, va: u64) -> Result<u32, ()> {
        let mut buf = [0u8; 4];
        self.read_bytes(va, &mut buf)?;
        Ok(u32::from_le_bytes(buf))
    }

    pub fn read_u64(&self, va: u64) -> Result<u64, ()> {
        let mut buf = [0u8; 8];
        self.read_bytes(va, &mut buf)?;
        Ok(u64::from_le_bytes(buf))
    }
}
