# 2. Bitmap frame allocator + `linked_list_allocator` heap

- Status: Accepted
- Date: 2026-12

## Context

The kernel needs simple physical frame allocation and a general heap without
pulling in a complex memory manager.

## Decision

- Physical frames: a bitmap covering 64 GiB (16 MiB frames), initialized from
  the bootloader memory map, frames below 1 MiB reserved.
- Kernel heap: 32 MiB of contiguous frames in the direct map, managed by
  `linked_list_allocator::LockedHeap` as the global allocator.
- User memory: per-process 4-level page tables; supervisor PML4 entries shared
  from the live kernel CR3, PML4 index 0 private for user space.

## Consequences

- Allocation logic is small and auditable; no free-list complexity in the
  frame allocator.
- The bitmap is a fixed 2 MiB BSS array; `init` resets it in place to avoid a
  stack overflow.
- Future demand paging, section objects and `MEM_DECOMMIT` will extend this
  design without replacing it.
