//! Kernel heap backed by a contiguous physical region in the direct map.

use super::frame;
use linked_list_allocator::LockedHeap;

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

/// Size of the kernel heap in 4 KiB pages (32 MiB).
const HEAP_PAGES: usize = 8192;

/// Initialize the global allocator. Must run after the frame allocator.
pub fn init() -> Result<(), &'static str> {
    let phys = frame::reserve_contiguous(HEAP_PAGES)
        .ok_or("not enough contiguous physical memory for the kernel heap")?;
    let start = frame::phys_to_virt(phys) as *mut u8;
    // SAFETY: The region is physically contiguous, reserved exclusively for the
    // heap and mapped by the bootloader's physical-memory mapping.
    unsafe {
        ALLOCATOR.lock().init(start, HEAP_PAGES * frame::PAGE_SIZE as usize);
    }
    Ok(())
}
