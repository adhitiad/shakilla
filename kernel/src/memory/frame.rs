//! Physical frame allocator (4 KiB pages) backed by a bitmap.
//!
//! The bitmap is sized for 64 GiB of physical memory (4 MiB of BSS across the
//! allocation and usable bitmaps), which is far beyond the current QEMU target
//! but keeps the allocator simple: no dynamic metadata, no dependency on the
//! heap.
//!
//! Invariants:
//! - `bits` has a set bit for every frame that is not free (reserved or
//!   allocated); `usable` has a set bit only for frames released from a
//!   bootloader `Usable` region above the low-memory reservation.
//! - A frame can be freed only if it is usable and currently allocated;
//!   reserved, unaligned, out-of-range and double frees are rejected and
//!   counted.
//! - `alloc_frame` returns a zeroed frame and is the only path that clears
//!   stale contents before handing a frame to a new owner.

use bootloader_api::info::{MemoryRegion, MemoryRegionKind};
use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;

pub const PAGE_SIZE: u64 = 4096;
/// Frames below 1 MiB are reserved for legacy BIOS structures, the VGA area
/// and real-mode trampolines.
pub const LOW_MEMORY_RESERVED: u64 = 0x10_0000;
/// 16M frames * 4 KiB = 64 GiB.
pub const MAX_FRAMES: usize = 16 * 1024 * 1024;
const WORDS: usize = MAX_FRAMES / 64;

static PHYS_OFFSET: AtomicU64 = AtomicU64::new(0);

/// Reason a `free_frame` request was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreeError {
    /// Physical address is not 4 KiB aligned.
    Unaligned,
    /// Physical address is outside the 64 GiB bitmap window.
    OutOfRange,
    /// Frame is below 1 MiB or was never released as usable by the boot map.
    Reserved,
    /// Frame is usable but already free (double free or invalid ownership).
    DoubleFree,
}

/// Allocator counters and capacity snapshot used for diagnostics and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameStats {
    /// Frames released as usable by `init`.
    pub total_frames: usize,
    /// Number of distinct usable RAM banks reported by the firmware map.
    pub usable_banks: usize,
    /// Frames currently free.
    pub free_frames: usize,
    /// Frames currently owned by the heap or by allocations.
    pub used_frames: usize,
    /// Highest `used_frames` observed since `init`.
    pub peak_used_frames: usize,
    /// Successful single-frame allocations.
    pub alloc_count: u64,
    /// Failed single-frame allocations (exhaustion).
    pub alloc_failures: u64,
    /// Successful `free_frame` calls.
    pub free_count: u64,
    /// Rejected `free_frame` calls on already-free frames.
    pub double_free_rejections: u64,
    /// Rejected `free_frame` calls for unaligned, reserved or out-of-range frames.
    pub invalid_free_rejections: u64,
    /// Successful `reserve_contiguous` calls.
    pub contiguous_reservations: u64,
    /// Failed `reserve_contiguous` calls.
    pub contiguous_failures: u64,
}

struct Bitmap {
    /// Set bit = frame is not free (reserved or allocated).
    bits: [u64; WORDS],
    /// Set bit = frame came from a usable bootloader region.
    usable: [u64; WORDS],
    /// Next word index to start scanning from (round-robin).
    next_word: usize,
    /// Number of words covering the highest usable frame.
    scan_words: usize,
    /// Number of distinct usable RAM banks released by `init` (firmware may
    /// report several non-contiguous ranges; they are never assumed to be one).
    bank_count: usize,
    total: usize,
    free: usize,
    peak_used: usize,
    alloc_count: u64,
    alloc_failures: u64,
    free_count: u64,
    double_free: u64,
    invalid_free: u64,
    contiguous_reservations: u64,
    contiguous_failures: u64,
}

impl Bitmap {
    /// Create a new bitmap with all frames reserved.
    ///
    /// This constructs two 2 MiB `[u64; WORDS]` arrays. That is intentional:
    /// the bitmap is fixed-size metadata used for the lifetime of the kernel,
    /// and it is only built once during static initialization.
    #[allow(clippy::large_unopt_stack_frames)]
    const fn new() -> Self {
        Self {
            bits: [u64::MAX; WORDS],
            usable: [0u64; WORDS],
            next_word: 0,
            scan_words: 0,
            bank_count: 0,
            total: 0,
            free: 0,
            peak_used: 0,
            alloc_count: 0,
            alloc_failures: 0,
            free_count: 0,
            double_free: 0,
            invalid_free: 0,
            contiguous_reservations: 0,
            contiguous_failures: 0,
        }
    }
}

static BITMAP: Mutex<Bitmap> = Mutex::new(Bitmap::new());

/// Set the physical-memory offset mapping (virtual = physical + offset).
pub fn set_phys_offset(offset: u64) {
    PHYS_OFFSET.store(offset, Ordering::Relaxed);
}

/// Physical-memory offset provided by the bootloader.
pub fn phys_offset() -> u64 {
    PHYS_OFFSET.load(Ordering::Relaxed)
}

/// Convert a physical address to a kernel virtual address via the direct map.
#[inline]
pub fn phys_to_virt(pa: u64) -> u64 {
    pa + phys_offset()
}

#[inline]
const fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}

#[inline]
const fn align_down(value: u64, align: u64) -> u64 {
    value & !(align - 1)
}

/// Release all usable memory regions reported by the bootloader into the bitmap.
pub fn init(regions: &[MemoryRegion]) {
    let mut bm = BITMAP.lock();
    // Reset in place: constructing `Bitmap::new()` as a temporary would place
    // the 4 MiB arrays on the kernel stack.
    bm.bits.fill(u64::MAX);
    bm.usable.fill(0);
    bm.next_word = 0;
    bm.scan_words = 0;
    bm.bank_count = 0;
    bm.total = 0;
    bm.free = 0;
    bm.peak_used = 0;
    bm.alloc_count = 0;
    bm.alloc_failures = 0;
    bm.free_count = 0;
    bm.double_free = 0;
    bm.invalid_free = 0;
    bm.contiguous_reservations = 0;
    bm.contiguous_failures = 0;
    let mut highest = 0usize;
    for region in regions {
        if region.kind != MemoryRegionKind::Usable {
            continue;
        }
        let start = align_up(region.start.max(LOW_MEMORY_RESERVED), PAGE_SIZE);
        let end = align_down(region.end, PAGE_SIZE);
        let first = (start / PAGE_SIZE) as usize;
        let last = ((end / PAGE_SIZE) as usize).min(MAX_FRAMES);
        if first >= last {
            continue;
        }
        highest = highest.max(last);
        crate::kprintln!(
            "[mem] usable bank {}: {:#x}..{:#x} ({} frames)",
            bm.bank_count,
            start,
            end,
            last - first
        );
        bm.bank_count += 1;
        for frame in first..last {
            let mask = 1u64 << (frame % 64);
            let word = frame / 64;
            if bm.usable[word] & mask == 0 {
                bm.usable[word] |= mask;
                bm.total += 1;
            }
            bm.bits[word] &= !mask;
        }
    }
    bm.free = bm.total;
    bm.scan_words = (highest + 63) / 64;
}

fn mark_used(bm: &mut Bitmap, frame: usize) {
    let mask = 1u64 << (frame % 64);
    if bm.bits[frame / 64] & mask == 0 {
        bm.bits[frame / 64] |= mask;
        bm.free -= 1;
        let used = bm.total - bm.free;
        if used > bm.peak_used {
            bm.peak_used = used;
        }
    }
}

/// Find the first free frame below `max_frame` in the round-robin scan window.
fn find_free(bm: &mut Bitmap, max_frame: usize) -> Option<usize> {
    let words = bm.scan_words.min(max_frame.div_ceil(64));
    if words == 0 {
        return None;
    }
    let start = bm.next_word % words;
    for offset in 0..words {
        let word_index = (start + offset) % words;
        let free_mask = bm.usable[word_index] & !bm.bits[word_index];
        if free_mask != 0 {
            let bit = free_mask.trailing_zeros() as usize;
            let frame = word_index * 64 + bit;
            // Only the last scanned word can contain a free bit past the
            // limit; earlier words are fully inside it. Skip bits past the
            // limit instead of aborting the whole scan.
            if frame >= max_frame {
                continue;
            }
            bm.next_word = (word_index + 1) % words;
            return Some(frame);
        }
    }
    None
}

/// Allocate one zeroed 4 KiB frame below `limit` bytes of physical address
/// space. Used for DMA buffers of devices with a narrower address width (for
/// example UHCI, which needs 32-bit physical addresses). Returns `None` when no
/// usable free frame lies below the limit.
pub fn alloc_frame_below(limit: u64) -> Option<u64> {
    let physical = (MAX_FRAMES as u64).saturating_mul(PAGE_SIZE);
    let max_frame = (limit.min(physical) / PAGE_SIZE) as usize;
    alloc_frame_inner(max_frame)
}

/// Allocate one zeroed 4 KiB frame. Returns its physical address.
pub fn alloc_frame() -> Option<u64> {
    alloc_frame_inner(MAX_FRAMES)
}

fn alloc_frame_inner(max_frame: usize) -> Option<u64> {
    let mut bm = BITMAP.lock();
    let Some(frame) = find_free(&mut bm, max_frame) else {
        bm.alloc_failures += 1;
        return None;
    };
    mark_used(&mut bm, frame);
    bm.alloc_count += 1;
    drop(bm);
    let pa = frame as u64 * PAGE_SIZE;
    // SAFETY: The frame is allocated and the direct physical map is active;
    // fastmem::zero writes exactly PAGE_SIZE bytes.
    unsafe {
        super::fastmem::zero(phys_to_virt(pa) as *mut u8, PAGE_SIZE as usize);
    }
    Some(pa)
}

/// Return a frame to the allocator.
///
/// Returns `Err` without changing allocator state when the address is
/// unaligned, outside the bitmap, reserved, or already free. Rejections are
/// counted in [`stats`].
///
/// # Safety
/// The caller must ensure the frame is no longer mapped or referenced anywhere.
pub unsafe fn free_frame(pa: u64) -> Result<(), FreeError> {
    if pa & (PAGE_SIZE - 1) != 0 {
        BITMAP.lock().invalid_free += 1;
        return Err(FreeError::Unaligned);
    }
    let frame = (pa / PAGE_SIZE) as usize;
    if frame >= MAX_FRAMES {
        BITMAP.lock().invalid_free += 1;
        return Err(FreeError::OutOfRange);
    }
    let mut bm = BITMAP.lock();
    let word = frame / 64;
    let mask = 1u64 << (frame % 64);
    if bm.usable[word] & mask == 0 {
        bm.invalid_free += 1;
        return Err(FreeError::Reserved);
    }
    if bm.bits[word] & mask == 0 {
        bm.double_free += 1;
        return Err(FreeError::DoubleFree);
    }
    bm.bits[word] &= !mask;
    bm.free += 1;
    bm.free_count += 1;
    Ok(())
}

/// Reserve `count` physically contiguous frames (used for the kernel heap).
///
/// A zero count, a count larger than the free-frame total, or a fragmented
/// bitmap with no run of `count` free frames returns `None`.
pub fn reserve_contiguous(count: usize) -> Option<u64> {
    reserve_contiguous_inner(count, MAX_FRAMES)
}

/// Reserve `count` physically contiguous frames whose first frame lies below
/// `limit` bytes of physical address space (DMA buffers of address-limited
/// devices). The whole run stays below the limit.
pub fn reserve_contiguous_below(count: usize, limit: u64) -> Option<u64> {
    let physical = (MAX_FRAMES as u64).saturating_mul(PAGE_SIZE);
    let max_frame = (limit.min(physical) / PAGE_SIZE) as usize;
    reserve_contiguous_inner(count, max_frame)
}

fn reserve_contiguous_inner(count: usize, max_frame: usize) -> Option<u64> {
    if count == 0 || count > MAX_FRAMES || max_frame == 0 {
        BITMAP.lock().contiguous_failures += 1;
        return None;
    }
    let mut bm = BITMAP.lock();
    if count > bm.free {
        bm.contiguous_failures += 1;
        return None;
    }
    let limit = (bm.scan_words * 64).min(max_frame);
    let mut run_start = 0usize;
    let mut run_len = 0usize;
    for frame in 0..limit {
        let word = frame / 64;
        let mask = 1u64 << (frame % 64);
        let free = bm.usable[word] & mask != 0 && bm.bits[word] & mask == 0;
        if free {
            if run_len == 0 {
                run_start = frame;
            }
            run_len += 1;
            if run_len == count {
                for f in run_start..run_start + count {
                    mark_used(&mut bm, f);
                }
                bm.contiguous_reservations += 1;
                return Some(run_start as u64 * PAGE_SIZE);
            }
        } else {
            run_len = 0;
        }
    }
    bm.contiguous_failures += 1;
    None
}

/// Number of free frames currently tracked by the allocator.
pub fn free_frames() -> usize {
    BITMAP.lock().free
}

/// Copy the allocator counters and capacity snapshot.
pub fn stats() -> FrameStats {
    let bm = BITMAP.lock();
    FrameStats {
        total_frames: bm.total,
        usable_banks: bm.bank_count,
        free_frames: bm.free,
        used_frames: bm.total - bm.free,
        peak_used_frames: bm.peak_used,
        alloc_count: bm.alloc_count,
        alloc_failures: bm.alloc_failures,
        free_count: bm.free_count,
        double_free_rejections: bm.double_free,
        invalid_free_rejections: bm.invalid_free,
        contiguous_reservations: bm.contiguous_reservations,
        contiguous_failures: bm.contiguous_failures,
    }
}

/// Zero all allocated frames to prevent data remanence on shutdown.
///
/// Walks the bitmap and writes zeros to every allocated (non-free) frame that
/// is also marked usable. Reserved frames (below 1 MiB, MMIO holes, etc.) and
/// frames that are not usable are skipped. The kernel image and page tables
/// are NOT excluded here — callers must ensure those ranges are not zeroed
/// (for example by not calling this while the kernel is still using them, or
/// by tracking the kernel's physical range separately).
///
/// On real hardware, this is followed by WBINVD to flush and write back CPU
/// caches. QEMU doesn't have physical caches, so INVD/WBINVD is a no-op there.
pub fn clear_allocated_frames() {
    let bm = BITMAP.lock();
    for word_idx in 0..bm.scan_words {
        let allocated_mask = bm.bits[word_idx];
        if allocated_mask == 0 {
            continue;
        }
        for bit_idx in 0..64 {
            if (allocated_mask >> bit_idx) & 1 == 1 {
                let frame_idx = word_idx * 64 + bit_idx;
                // Only zero frames that are both allocated and usable.
                // Reserved frames (below 1 MiB, MMIO holes, etc.) have
                // usable == 0 and must not be zeroed.
                if bm.usable[word_idx] & (1u64 << bit_idx) == 0 {
                    continue;
                }
                // Frames below 1 MiB are in the reserved/BIOS area and must
                // not be zeroed.
                if frame_idx < (1 * 1024 * 1024 / PAGE_SIZE as usize) {
                    continue;
                }
                let pa = frame_idx as u64 * PAGE_SIZE;
                // SAFETY: Frame is allocated and mapped in the direct physical
                // memory map; we zero it to prevent data remanence
                unsafe {
                    let va = phys_to_virt(pa) as *mut u8;
                    core::ptr::write_bytes(va, 0, PAGE_SIZE as usize);
                }
            }
        }
    }
    drop(bm);

    // SAFETY: Requires ring-0 privilege; caller has it.
    // WBINVD writes back and invalidates CPU caches, preventing data loss on
    // real hardware. QEMU doesn't have physical caches, so WBINVD is a no-op.
    unsafe {
        core::arch::asm!("wbinvd", options(nostack));
    }
}
