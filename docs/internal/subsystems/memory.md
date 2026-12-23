# Memory Subsystem

See also [ADR 0002: bitmap frame allocator + heap](../adr/0002-memory.md) and
the [TASK-10 design note](../processing/task-10-memory-invariants.md).

## Physical frames (`memory/frame.rs`)

- One bitmap covers 16,777,216 frames of 4 KiB (64 GiB): `bits` marks every
  frame that is not free and `usable` marks only frames released from a
  bootloader `Usable` region above the 1 MiB low-memory reservation. That is
  4 MiB of BSS for the two bitmaps.
- `init` starts with all frames marked used, then releases usable regions from
  the bootloader memory map; each distinct usable bank is printed as
  `[mem] usable bank N: start..end (frames)` and counted in
  `FrameStats.usable_banks`. Physical memory is never assumed to be one
  contiguous range.
- `alloc_frame` returns a zeroed frame scanning round-robin and is the only
  path that clears stale contents before handing a single-page frame to a new
  owner. `alloc_frame_below(limit)` applies the same logic but never returns a
  frame at or above a physical-address limit; UHCI DMA uses it with 4 GiB
  because the controller performs 32-bit bus-mastering.
- `free_frame(pa) -> Result<(), FreeError>` accepts only 4 KiB-aligned,
  in-range, usable frames that are currently allocated; unaligned,
  out-of-range, reserved and already-free frames return `Unaligned`,
  `OutOfRange`, `Reserved` or `DoubleFree` and increment rejection counters
  without changing the free count.
- `reserve_contiguous(count)` requires `1..=MAX_FRAMES`, `count <= free` and an
  actual run of `count` free usable frames. It is used only for the boot-time
  kernel heap and does not zero the reserved frames individually.
- `stats() -> FrameStats` exposes total/free/used/peak frames plus allocation,
  failure, free, double-free, invalid-free and contiguous-reservation counters.
- Direct map: `phys_to_virt(pa) = pa + PHYS_OFFSET` from `BootInfo`.

## Kernel heap (`memory/heap.rs`)

32 MiB (8192 frames) contiguous physical frames in the direct map managed by
`linked_list_allocator::LockedHeap` as the global allocator. `heap::init`
returns `Result<(), &'static str>`; boot failure goes through `init_failed`
rather than a panic. `heap::stats() -> HeapStats` reports
`total_bytes`/`used_bytes`/`free_bytes`. The heap is fixed for the kernel
lifetime; allocation failure from the global allocator is fatal. Clippy denies
`unwrap_used`/`expect_used` for the kernel.

Capacity policy (TASK-14 Phase C, see
[the decision note](../processing/task-14-phase-c-allocator-decision.md)): the
full workload peaks at ~8.5 MiB of the 32 MiB region and per-process caps bound
single-process consumption, so the fixed size is kept with a documented
revisit trigger (sustained use above ~16 MiB). Growth is deferred because the
heap is a boot-time direct-map region implicitly shared by every process
address space; extending it later requires a cross-PML4 mapping protocol.

## Paging (`memory/paging.rs`)

- 4-level x86_64 tables. `AddressSpace` owns the PML4 physical root.
- `AddressSpace::new(kernel_root)` copies present supervisor-only PML4 entries
  from indices 1..511 and leaves slot 0 private to the process. All current
  user mappings live below 512 GiB (`0x0000_0080_0000_0000`), the `USER_LIMIT`
  checked by `map_page`, `protect_page` and `unmap_page`.
- Intermediate tables are allocated `PRESENT | WRITABLE | USER`; leaf
  permissions come from `PAGE_USER`, `PAGE_WRITABLE`, `PAGE_NX` (the
  `PAGE_HUGE` bit is stripped from leaf flags).
- `walk_user_leaf` follows only present, user, non-huge intermediate entries,
  so a process can never modify or unmap a shared supervisor kernel mapping.
  Shared supervisor paths return errors/`None` from `map_page`, `protect_page`
  and `unmap_page`.
- `map_page` rolls back every intermediate table it created when a later
  allocation fails (parent entries cleared, tables freed in reverse order).
  `map_new_page` frees its allocated leaf when `map_page` fails, so a failed
  mapping leaves no partial table chain or translation.
- `protect_page` changes an owned leaf between permission combinations
  (including user RX, RO+NX, RW+NX and supervisor/no-access). `unmap_page`
  returns the leaf frame and clears the entry for any owned leaf, including a
  supervisor `PAGE_NOACCESS` leaf in a private table; intermediate tables that
  become completely empty are freed bottom-up (demand-zero markers count as
  entries and keep their table alive).
- Local invalidation: every present-to-absent, permission or present-mapping
  write invalidates the leaf with `invlpg` when the changed space is the one
  loaded in CR3 (`AddressSpace::invalidate`). No PCID is used, so a CR3 load
  also flushes the whole TLB. Remote shootdown is not implemented; see the
  [Phase E TLB contract](../processing/task-14-phase-e-tlb-contract.md).
- Helpers: `map_page`, `map_new_page`, `protect_page`, `unmap_page`,
  `is_range_free`, `find_free_region`, byte/u16/u32/u64 read/write.
- Kernel-side `write_bytes` writes through the direct map regardless of leaf
  permissions. That is how the loader copies sections, applies final
  protections, patches relocations and fills the IAT on read-only pages.
- EFER.NXE is enabled before any NX page is mapped.

## Virtual layout highlights

| Range | Purpose |
| --- | --- |
| `0x0000_0080_0000_0000` | User address limit (exclusive) |
| `0x1400_0000_000` | `hello.exe` preferred base |
| `0x1800_0000_000` / `0x1802_0000_000` | `ntdll.dll` / `kernel32.dll` preferred bases |
| `0x4000_0000`..`0x4100_0000` | First created-thread user stack |
| `0x5000_0000`..`0x5010_0000` | Main user stack |
| `0x6000_0000` / `0x6100_0000` | Main TEB / created-thread TEB pool |
| `0x6000_1000` / `0x6000_2000` | PEB / process parameters |
| `0x7000_0000`..`0x7F00_0000` | Zero-based `VirtualAlloc` search window |
| `0x1_0000_0000`..`0x3_0000_0000` | Loader fallback base window |
| `0x1000_0000_0000`, `0x1800_0000_0000`, `0x2800_0000_0000` | Kernel image, bootloader stack, physical direct map (shared) |

## Virtual-memory areas (`memory/vm/`)

TASK-14 Phase A replaces the per-allocation record list with an explicit VMA
model. `ProcessState.vm` is a `VmList` of sorted, non-overlapping `VmArea`
records `{ base, size, reservation, state, protect, kind }`:

- `state` is `Reserved` (address range owned, no page mapped) or `Committed`.
  Fixed kernel areas are fully mapped when committed; private anonymous areas
  carry demand-zero markers until first access.
- `reservation` is the base returned by the original reservation. Commit and
  decommit split one reservation into several areas that share it; release
  acts on the whole reservation from its base.
- `kind` records who created the area: `Private` (allocator-owned), `Image`,
  `Stack`, `Guard`, `Teb`, `Environment`, `Trampoline`. Only `Private` areas
  can be changed through the user allocator API.

Operations (`reserve`, `commit`, `decommit`, `release`, `protect`,
`register_fixed`, `remove_fixed`) are atomic: a rejected or failed operation
restores the previous list and page-table state. The zero-based search
consults both the VMA list and the page tables, so a reserved-only range is
never handed out twice. Images, the main stack, its guard, TEB/PEB/parameters,
the trampoline and created-thread stacks/TEBs are registered at creation, so
allocator placements and thread stacks cannot overlap them.

Stack policy (`memory/vm/stack.rs`): every stack has a 64 KiB reserved guard
below it (`STACK_GUARD_SIZE`) with no page mapped. The main stack is 1 MiB and
created thread stacks are 1 MiB..16 MiB. `StackBounds` classifies guard and
committed fault addresses and caps growth at the declared maximum; the current
layouts declare no slack, so the guard is a hard bound.

## Demand-zero faults (`memory/paging/demand.rs`, `memory/vm/fault.rs`)

`VmList::commit` records a not-present leaf entry carrying
`PAGE_DEMAND_ZERO` plus the requested protection instead of mapping a page.
The first access resolves it: the #PF handler classifies the error code, and
only a user not-present fault on a marker that allows the access is served
with one zeroed frame. Protection violations, reserved-bit faults, shadow-stack
faults and kernel faults are never resolved. `user::check_range` applies the
same resolver to syscall buffers, so a fresh `VirtualAlloc` buffer can be
passed to `ReadFile`/`WriteFile` without an eager page. Unmap, decommit and
release clear markers; teardown skips them because they own no frame.

## Invariants

1. **Frame ownership:** each usable frame is free or owned by exactly one
   owner (heap, page table, leaf page, loader/process allocation). Reserved
   and non-usable frames are never handed out or freed.
2. **Zeroing:** every frame handed to a single-page owner by `alloc_frame` is
   zeroed first; dirty frames reallocated after free are cleared again.
3. **Contiguous allocation:** `reserve_contiguous` never succeeds unless a
   real run of the requested length exists; boundary and fragmentation
   requests fail with a counted `None`.
4. **Page-table lifetime:** intermediate tables belong to exactly one
   `AddressSpace`; failed mappings release tables they created, empty tables
   are released when their last leaf is unmapped, and `destroy_space` releases
   all private user leaves, tables and the root bottom-up.
5. **Permissions and isolation:** user mappings stay below `USER_LIMIT` and
   carry the requested `PAGE_USER`/`PAGE_WRITABLE`/`PAGE_NX` bits; supervisor
   kernel entries shared from the kernel PML4 are never exposed to user mode,
   modified or freed by a process. W^X holds for every user mapping: the PE
   loader rejects RWX sections and the allocator rejects
   `PAGE_EXECUTE_READWRITE`.
6. **Teardown:** `destroy_space` clears every PML4 entry (including shared
   supervisor copies) before freeing children/root, and never touches shared
   kernel tables themselves.
7. **VMA ownership:** every user address range has at most one owner in the
   VMA list, and areas never overlap. A range is allocatable only when it is
   free in both the VMA list and the page tables. Fixed kernel-created areas
   are never modified by the user allocator API.
8. **VMA atomicity:** reserve/commit/decommit/release/protect either complete
   fully or leave the VMA list and page tables exactly as they were. Frames are
   only freed after their translation is cleared.
9. **Demand-zero markers:** a committed private page is either present with
   its recorded protection or a not-present marker with the same protection.
   A marker is materialized only for a user-accessible page compatible with
   the access; it never masks a protection violation or a kernel fault.
10. **Marker ownership:** markers own no frame. Unmap, decommit and release
    clear them, and teardown ignores them because they hold no frame.
11. **TLB consistency:** before a frame is freed or an address reused, the
    local TLB entry of every changed translation is invalidated when the
    address space is current. Remote CPUs are only safe while the single-owner
    mutation invariant holds; multi-core mutation stays disabled until
    TASK-13 implements remote shootdown.

## Diagnostics and self-tests

- `memory::snapshot()` returns `MemorySnapshot { frames, heap }`;
  `memory::print_snapshot(tag)` prints:
  `[mem] <tag> frames total=... banks=... free=... used=... peak=... alloc_ok=...
  alloc_fail=... free_ok=... double_free=... invalid_free=... contig_ok=...
  contig_fail=... | heap total=... used=... free=...`.
- Per-process accounting: `VmList::stats(&space)` yields `areas`,
  `reserved_bytes`, `committed_bytes`, `resident_bytes` (present leaves
  counted from the page tables), `private_bytes` and `fixed_bytes`;
  `memory::print_vm_snapshot(tag, pid, stats)` prints one `[vm]` line at
  `boot`, process `exit` and `reap` (just before teardown). `unbacked` is the
  derived committed-minus-resident demand-zero remainder. Pinned and
  reclaimable memory are not tracked yet: DMA buffers are single-owner
  (TASK-15) and there is no reclaim policy (no swap/page cache, TASK-18).
- Snapshots are emitted at `boot`, `after_selftest` and `exit`
  (`syscalls/process.rs::exit_process`). There is no diagnostic syscall.
- `memory::selftest::run()` runs once after `arch::syscall::init()` (EFER.NXE)
  and before `process::start()`. It checks frame allocate/free, rejection
  errors, zeroing, exhaustion, fragmentation, contiguous boundaries, page
  permissions/isolation, partial-map rollback under real frame exhaustion,
  teardown safety and 16 create/map/unmap/destroy lifecycle rounds, restoring
  the exact baseline free-frame count. It prints `MEM_SELFTEST_OK` or
  `MEM_SELFTEST_FAIL <check>`; `xtask` requires the OK marker and rejects the
  FAIL marker.
- User-mode stress in `userland/samples/conformance_mem.c` (linked into
  `Apps/hello.exe`) runs VirtualAlloc/VirtualFree churn, small-stack thread
  create/wait/close cycles and child process create/wait/close cycles with
  live parent allocations. It prints `MEM_STRESS_OK` / `MEM_STRESS_FAIL`;
  `xtask` requires the OK marker and rejects the FAIL marker.

## Address-space teardown (`memory/teardown.rs`)

`destroy_space(space)` frees a process's user address space: it walks PML4
slots 0..511 and for every present `PAGE_USER` non-huge entry clears the slot,
frees the private user leaf frames and page-table frames bottom-up and then the
child table frame. Supervisor-only entries copied from the kernel PML4 at
creation are shared and left untouched; after the walk every root entry
(including the shared copies) is cleared before freeing the PML4 root.
Preconditions: the space must not be loaded in CR3 and must not be destroyed
twice. On `map_page` failure during `NtCreateThread` or loader mappings, any
frames already mapped are released with `unmap_and_free` so a failed syscall
leaves no partial mapping behind. The only callers are
`syscalls/reap.rs::finish_syscall`, which runs after the scheduler has switched
to the next process, and the rollback path of `NtCreateProcess` for a space
that was never made current.

## Baseline limits for TASK-14 (measured on 256 MiB QEMU, TASK-10)

- **Physical memory:** 243.4 MiB usable on BIOS (62,319 frames) and 237.7 MiB
  on UEFI (60,860 frames); boot uses 8,211 frames (32.1 MiB, mostly the 32 MiB
  heap). After the self-test, frame counts return exactly to the boot
  baseline; the recorded peak (BIOS 62,319 / UEFI 60,860) is from the
  deliberate exhaustion phase.
- **Allocator metadata:** fixed 4 MiB BSS bitmap pair for 64 GiB; 4 KiB pages
  only; round-robin word scan for single frames and a linear scan from frame 0
  for contiguous runs; no frame pools/order lists.
- **Heap:** fixed 32 MiB; exit snapshot after the full workload shows
  8,450,144 bytes used and 25,104,288 bytes free; no growth or per-allocation
  failure handling at the global-allocator boundary.
- **Virtual memory surface:** the VMA model above tracks ownership;
  `MEM_RESERVE`, partial `MEM_COMMIT` and `MEM_DECOMMIT` are supported with a
  base-0 search in `0x7000_0000..0x7F00_0000` at 64 KiB granularity and a
  256 MiB per-call cap. Committed private pages are demand-zero: a zeroed frame
  is materialized on first access. There is no user `VirtualProtect` syscall
  yet, no copy-on-write, shared memory, swap or huge pages.
- **Page faults:** kernel faults are fatal. User not-present faults on
  committed private anonymous pages are demand-zero resolved before VEH;
  protection violations and guard hits still go to VEH only (no stack
  growth yet).
- **Reclamation:** empty intermediate tables are freed when their last leaf is
  unmapped. Exited thread stacks/TEBs are released only at process teardown;
  zombie process address spaces are released after the next scheduler CR3
  switch. No per-frame reference counts, 5-level paging or cross-core TLB
  shootdown (SMP protocol is TASK-13); per-process VMA accounting exists but
  pinned/reclaimable memory is not tracked.
- **Diagnostics:** global serial-only counters at boot, after self-test and at
  exit, plus per-process `[vm]` accounting (reserved/committed/resident/
  private/fixed) at boot, exit and reap; no user-queryable accounting and no
  pinned/reclaimable tracking yet.
