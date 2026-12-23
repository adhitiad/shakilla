//! Memory management: physical frames, kernel heap, per-process paging,
//! teardown and boot-time invariant self-tests.

pub mod fastmem;
pub mod frame;
pub mod heap;
pub mod paging;
pub mod selftest;
pub mod teardown;
pub mod vm;

/// Combined frame-allocator and kernel-heap diagnostic snapshot.
#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub frames: frame::FrameStats,
    pub heap: heap::HeapStats,
}

/// Take a coherent diagnostic snapshot of the memory subsystem.
pub fn snapshot() -> MemorySnapshot {
    MemorySnapshot {
        frames: frame::stats(),
        heap: heap::stats(),
    }
}

/// Print one line of memory counters with a stable `[mem]` tag. Used at boot,
/// after the invariant self-test and when the last user process exits so leak
/// counters are visible in the serial log.
pub fn print_snapshot(tag: &str) {
    let snapshot = snapshot();
    let frames = snapshot.frames;
    let heap = snapshot.heap;
    crate::kprintln!(
        "[mem] {} frames total={} banks={} free={} used={} peak={} alloc_ok={} alloc_fail={} free_ok={} double_free={} invalid_free={} contig_ok={} contig_fail={} | heap total={} used={} free={}",
        tag,
        frames.total_frames,
        frames.usable_banks,
        frames.free_frames,
        frames.used_frames,
        frames.peak_used_frames,
        frames.alloc_count,
        frames.alloc_failures,
        frames.free_count,
        frames.double_free_rejections,
        frames.invalid_free_rejections,
        frames.contiguous_reservations,
        frames.contiguous_failures,
        heap.total_bytes,
        heap.used_bytes,
        heap.free_bytes
    );
}

/// Print one line of per-process virtual-memory accounting with a stable
/// `[vm]` tag. `unbacked` is committed-but-not-resident memory (demand-zero
/// pages that have not been touched yet).
pub fn print_vm_snapshot(tag: &str, pid: u32, stats: vm::VmStats) {
    crate::kprintln!(
        "[vm] {} pid={} areas={} reserved={} committed={} resident={} unbacked={} private={} fixed={}",
        tag,
        pid,
        stats.areas,
        stats.reserved_bytes,
        stats.committed_bytes,
        stats.resident_bytes,
        stats.committed_bytes.saturating_sub(stats.resident_bytes),
        stats.private_bytes,
        stats.fixed_bytes
    );
}
