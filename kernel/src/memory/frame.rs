//! Physical frame allocator (4 KiB pages) backed by a bitmap.
//!
//! The bitmap is sized for 64 GiB of physical memory (2 MiB of BSS), which is
//! far beyond the current QEMU target but keeps the allocator simple: no
//! dynamic metadata, no dependency on the heap.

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

struct Bitmap {
    /// Set bit = frame is in use. Initialized to all-ones (reserved).
    bits: [u64; WORDS],
    /// Next word index to start scanning from (round-robin).
    next_word: usize,
    free: usize,
}

impl Bitmap {
    /// Create a new bitmap with all bits set (all frames reserved).
    ///
    /// This constructs a 2 MiB `[u64; WORDS]` array. That is intentional: the
    /// bitmap is a fixed-size metadata structure used for the lifetime of the
    /// kernel, and it is only built once during static initialization, so the
    /// transient stack usage is bounded and safe.
    #[allow(clippy::large_unopt_stack_frames)]
    const fn new() -> Self {
        Self {
            bits: [u64::MAX; WORDS],
            next_word: 0,
            free: 0,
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
    // Reset in place: constructing `Bitmap::new()` as a temporary would place a
    // 2 MiB array on the kernel stack.
    bm.bits.fill(u64::MAX);
    bm.next_word = 0;
    bm.free = 0;
    for region in regions {
        if region.kind != MemoryRegionKind::Usable {
            continue;
        }
        let start = align_up(region.start.max(LOW_MEMORY_RESERVED), PAGE_SIZE);
        let end = align_down(region.end, PAGE_SIZE);
        let first = (start / PAGE_SIZE) as usize;
        let last = ((end / PAGE_SIZE) as usize).min(MAX_FRAMES);
        for frame in first..last {
            let mask = 1u64 << (frame % 64);
            let word = &mut bm.bits[frame / 64];
            if *word & mask != 0 {
                *word &= !mask;
                bm.free += 1;
            }
        }
    }
}

fn mark_used(bm: &mut Bitmap, frame: usize) {
    let mask = 1u64 << (frame % 64);
    if bm.bits[frame / 64] & mask == 0 {
        bm.bits[frame / 64] |= mask;
        bm.free -= 1;
    }
}

/// Allocate one zeroed 4 KiB frame. Returns its physical address.
pub fn alloc_frame() -> Option<u64> {
    let mut bm = BITMAP.lock();
    let start = bm.next_word % WORDS;
    let mut found = None;
    for offset in 0..WORDS {
        let word_index = (start + offset) % WORDS;
        let word = bm.bits[word_index];
        if word != u64::MAX {
            let bit = word.trailing_ones() as usize;
            let frame = word_index * 64 + bit;
            bm.next_word = (word_index + 1) % WORDS;
            mark_used(&mut bm, frame);
            found = Some(frame);
            break;
        }
    }
    drop(bm);
    let frame = found?;
    let pa = frame as u64 * PAGE_SIZE;
    // SAFETY: The frame is allocated and the direct physical map is active.
    unsafe {
        core::ptr::write_bytes(phys_to_virt(pa) as *mut u8, 0, PAGE_SIZE as usize);
    }
    Some(pa)
}

/// Return a frame to the allocator.
///
/// # Safety
/// The caller must ensure the frame is no longer mapped or referenced anywhere.
pub unsafe fn free_frame(pa: u64) {
    let frame = (pa / PAGE_SIZE) as usize;
    if frame >= MAX_FRAMES || frame as u64 * PAGE_SIZE < LOW_MEMORY_RESERVED {
        return;
    }
    let mut bm = BITMAP.lock();
    let mask = 1u64 << (frame % 64);
    if bm.bits[frame / 64] & mask != 0 {
        bm.bits[frame / 64] &= !mask;
        bm.free += 1;
    }
}

/// Reserve `count` physically contiguous frames (used for the kernel heap).
pub fn reserve_contiguous(count: usize) -> Option<u64> {
    let mut bm = BITMAP.lock();
    let mut run_start = 0usize;
    let mut run_len = 0usize;
    for frame in 0..MAX_FRAMES {
        let free = bm.bits[frame / 64] & (1u64 << (frame % 64)) == 0;
        if free {
            if run_len == 0 {
                run_start = frame;
            }
            run_len += 1;
            if run_len == count {
                for f in run_start..run_start + count {
                    mark_used(&mut bm, f);
                }
                return Some(run_start as u64 * PAGE_SIZE);
            }
        } else {
            run_len = 0;
        }
    }
    None
}

/// Number of free frames currently tracked by the allocator.
pub fn free_frames() -> usize {
    BITMAP.lock().free
}

/// Highest usable physical address (exclusive) as reported at init time.
/// Exported for potential external use; not called within the kernel crate.
#[allow(dead_code)]
pub fn total_frames() -> usize {
    MAX_FRAMES
}
