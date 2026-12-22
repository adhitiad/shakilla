# Memory Subsystem

See also [ADR 0002: bitmap frame allocator + heap](../adr/0002-memory.md).

## Physical frames (`memory/frame.rs`)

- One bitmap covers 16,777,216 frames of 4 KiB (64 GiB). `init` marks all
  frames used, then frees usable regions from the bootloader memory map;
  frames below 1 MiB stay reserved.
- `alloc_frame` returns a zeroed frame scanning round-robin; `free_frame`
  releases it; `reserve_contiguous` reserves physically contiguous frames for
  the kernel heap.
- Direct map: `phys_to_virt(pa) = pa + PHYS_OFFSET` from `BootInfo`.

## Kernel heap (`memory/heap.rs`)

32 MiB contiguous frames in the direct map managed by
`linked_list_allocator::LockedHeap` as the global allocator. `heap::init`
returns `Result<(), &'static str>`; boot failure goes through `init_failed`
rather than a panic. Clippy denies `unwrap_used`/`expect_used` for the kernel.

## Paging (`memory/paging.rs`)

- 4-level x86_64 tables. `AddressSpace` owns the PML4 physical root.
- `AddressSpace::new(kernel_root)` copies present supervisor-only PML4 entries
  from indices 1..511 and leaves slot 0 private to the process. All current
  user mappings live below 512 GiB (`0x0000_0080_0000_0000`).
- Intermediate tables are allocated `PRESENT | WRITABLE | USER`; leaf
  permissions come from `PAGE_USER`, `PAGE_WRITABLE`, `PAGE_NX`.
- Helpers: `map_page`, `map_new_page`, `protect_page`, `unmap_page`,
  `is_range_free`, `find_free_region`, byte/u16/u32/u64 read/write.
- Kernel-side `write_bytes` writes through the direct map regardless of leaf
  permissions. That is how the loader copies sections, applies final
  protections, patches relocations and fills the IAT on read-only pages.
- EFER.NXE is enabled before any NX page is mapped.

## Virtual layout highlights

| Range | Purpose |
| --- | --- |
| `0x1400_0000_000` | `hello.exe` preferred base |
| `0x1800_0000_000` / `0x1802_0000_000` | `ntdll.dll` / `kernel32.dll` preferred bases |
| `0x4000_0000`..`0x4100_0000` | First created-thread user stack |
| `0x5000_0000`..`0x5010_0000` | Main user stack |
| `0x6000_0000` / `0x6100_0000` | Main TEB / created-thread TEB pool |
| `0x6000_1000` / `0x6000_2000` | PEB / process parameters |
| `0x7000_0000`..`0x7F00_0000` | Zero-based `VirtualAlloc` search window |
| `0x1_0000_0000`..`0x3_0000_0000` | Loader fallback base window |
| `0x1000_0000_0000`, `0x1800_0000_0000`, `0x2800_0000_0000` | Kernel image, bootloader stack, physical direct map (shared) |

## Invariants and limits

- Every user range must stay below `0x0000_8000_0000_0000` and be mapped with
  `PAGE_USER`; syscall write paths also require `PAGE_WRITABLE`.
- `NtAllocateVirtualMemory` supports only `MEM_RESERVE | MEM_COMMIT`,
  `ZeroBits <= 16`, up to 256 MiB per call; `MEM_DECOMMIT` is unsupported.
- No demand paging, no copy-on-write, no shared memory sections yet.
- User address-space root is switched per process (CR3 swap in
  `syscalls::switch_to_process`/process scheduling); multiple processes exist
  via `NtCreateProcess` (SSN `0x17`), each with its own `AddressSpace`.

## Address-space teardown (`memory/teardown.rs`)

`destroy_space(space)` frees a process's user address space: it walks the
private PML4 slot-0 subtree (user mappings live below 512 GiB), frees every
mapped user leaf frame together with the page-table frames that hold them,
and releases the PML4 root page itself. Shared kernel slots (1..511) and the
direct map are untouched. Preconditions: the space must not be loaded in CR3.
The only callers are `syscalls/reap.rs::finish_syscall`, which runs after the
scheduler has switched to the next process, and the rollback path of
`NtCreateProcess` for a space that was never made current.
