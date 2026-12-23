//! Kernel heap backed by a contiguous physical region in the direct map.

use super::frame;
use linked_list_allocator::LockedHeap;

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

/// Size of the kernel heap in 4 KiB pages (32 MiB).
const HEAP_PAGES: usize = 8192;
/// Size of the kernel heap in bytes.
pub const HEAP_SIZE: usize = HEAP_PAGES * frame::PAGE_SIZE as usize;

/// Heap capacity and usage snapshot for diagnostics and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapStats {
    /// Total bytes managed by the global allocator.
    pub total_bytes: usize,
    /// Bytes currently handed out to allocations.
    pub used_bytes: usize,
    /// Bytes currently available for allocation.
    pub free_bytes: usize,
}

/// Initialize the global allocator. Must run after the frame allocator.
pub fn init() -> Result<(), &'static str> {
    let phys = frame::reserve_contiguous(HEAP_PAGES)
        .ok_or("not enough contiguous physical memory for the kernel heap")?;
    let start = frame::phys_to_virt(phys) as *mut u8;
    // SAFETY: The region is physically contiguous, reserved exclusively for the
    // heap and mapped by the bootloader's physical-memory mapping.
    unsafe {
        ALLOCATOR.lock().init(start, HEAP_SIZE);
    }
    Ok(())
}

/// Copy the heap capacity and usage counters.
pub fn stats() -> HeapStats {
    let heap = ALLOCATOR.lock();
    HeapStats {
        total_bytes: heap.size(),
        used_bytes: heap.used(),
        free_bytes: heap.free(),
    }
}
