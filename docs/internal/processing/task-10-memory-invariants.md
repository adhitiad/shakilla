# TASK-10 Design Note — Memory-Management Invariants and Stress Tests

- Task: [TASK-10](../in-progress/TASK-10-memory-management-invariants.md)
- Audit: A-10
- Branch: `task-10-memory-invariants`
- Depends on: TASK-05
- Code commits: `72b2a2a`, `303648a`

## Problem (as of TASK-10 start)

The kernel had a bitmap frame allocator, a fixed 32 MiB kernel heap and
4-level per-process paging, but the invariants existed only implicitly:

- `free_frame` returned `()` and silently ignored unaligned, reserved,
  out-of-range and already-free frames; there were no failure counters.
- `reserve_contiguous` only checked `count <= free` and then scanned the
  bitmap; a fragmented pool could be accepted as "enough" before the scan
  failed, and there were no contiguous-allocation counters.
- `map_page` allocated intermediate page tables in sequence and returned
  `Err(())` on a failed allocation without releasing the tables it had just
  created, leaving unreachable page-table frames behind under memory pressure.
- `protect_page` and `unmap_page` walked any present page-table chain,
  including supervisor entries copied from the kernel PML4, and could modify
  or unmap shared kernel mappings.
- `destroy_space` freed user leaves and page tables bottom-up but did not clear
  all PML4 entries (including shared supervisor copies) before releasing the
  root.
- There were no leak or rejection counters, no boot-time invariant self-test,
  and no repeated process/thread/address-space stress test.

## Invariants

### Physical frames (`memory/frame.rs`)

- A frame is either reserved, free, or owned by exactly one owner. `bits` has
  a set bit for every frame that is not free; `usable` has a set bit only for
  frames released from a bootloader `Usable` region above the 1 MiB low-memory
  reservation.
- Frame 0..1 MiB, non-usable bootloader regions and frames above the 64 GiB
  bitmap are never allocatable and never freeable.
- `free_frame` accepts only 4 KiB-aligned, in-range, usable frames that are
  currently allocated. It returns `FreeError::Unaligned`, `OutOfRange`,
  `Reserved` or `DoubleFree` otherwise and counts the rejection without
  changing the free count.
- `alloc_frame` returns a zeroed frame and is the only path that clears stale
  contents before handing a frame to a new single-page owner. A frame freed
  dirty is therefore zeroed again when reallocated.
- `reserve_contiguous` accepts only `1..=MAX_FRAMES`, requires `count <= free`,
  and finds an actual run of `count` free usable frames. `count == 0`, counts
  above `MAX_FRAMES`, counts above the free total and fragmented requests fail
  with a counted `None`. Its frames are used for the boot-time kernel heap and
  are not individually zeroed.
- `FrameStats` exposes total/free/used/peak counts and allocation, failure,
  free, double-free, invalid-free and contiguous-reservation counters.

### Kernel heap (`memory/heap.rs`)

- The heap is 32 MiB (8192 frames) reserved at boot from a contiguous physical
  run and mapped through the bootloader direct map.
- `heap::stats()` returns `HeapStats { total_bytes, used_bytes, free_bytes }`
  from the global `LockedHeap`. Heap capacity is fixed for the kernel lifetime.

### Paging and permissions (`memory/paging.rs`)

- User virtual addresses must be 4 KiB aligned and strictly below
  `USER_LIMIT` (`0x0000_8000_0000_0000`); `map_page`, `protect_page` and
  `unmap_page` reject addresses outside that range.
- Intermediate tables are private and allocated `PRESENT | WRITABLE | USER`.
  `walk_user_leaf` walks only present, user, non-huge intermediate entries;
  supervisor entries (shared kernel mappings) and huge entries are never
  followed or modified by a process.
- A failed `map_page` frees every intermediate table created by that call in
  reverse order and clears the corresponding parent entry before returning
  `Err(())`. `map_new_page` frees the leaf frame it allocated if `map_page`
  fails, so a failed mapping leaves no translation, leaf or table behind.
- Leaf permissions are exactly the requested `PAGE_USER`, `PAGE_WRITABLE`,
  `PAGE_NX` bits (the `PAGE_HUGE` bit is stripped from leaf flags).
  `protect_page` can change user leaves between RW+NX, RO+NX, RX and
  supervisor/no-access states, but refuses shared supervisor paths.
- `unmap_page` returns the frame of an owned leaf, including a supervisor
  `PAGE_NOACCESS` leaf in a private user table, and clears the leaf entry.
  It refuses shared supervisor paths. Intermediate page tables are retained
  until `destroy_space` (they are not reclaimed on unmap).
- `AddressSpace::new(kernel_root)` copies present supervisor-only PML4 entries
  from indices 1..511; slot 0 is private user space.

### Address-space teardown (`memory/teardown.rs`)

- `destroy_space` requires that the space is not loaded in CR3 and has not
  been destroyed before. It walks PML4 slots 0..511, and for every present
  `PAGE_USER` non-huge entry clears the slot, frees the private subtree
  bottom-up (leaves, page-table frames) and frees the child table frame.
- Shared supervisor entries copied from the kernel PML4 are never modified and
  their tables are never freed. After all slots are processed every root entry
  (including the shared supervisor copies) is cleared before the root frame is
  freed.
- A huge mapping is never created by Shakilla; if one appears in teardown its
  sub-frames are not guessed and are left alone.
- `syscalls/reap.rs` calls `destroy_space` after the scheduler has switched to
  another process; `NtCreateProcess` failure paths destroy a space that was
  never made current.

## Implementation

### Counters and diagnostic snapshots

- `memory::frame::{FrameStats, FreeError, stats}` and
  `memory::heap::{HeapStats, stats}` provide the counters.
- `memory::snapshot()` returns `MemorySnapshot { frames, heap }`;
  `memory::print_snapshot(tag)` emits one stable serial line:
  `[mem] <tag> frames total=... free=... used=... peak=... alloc_ok=...
  alloc_fail=... free_ok=... double_free=... invalid_free=... contig_ok=...
  contig_fail=... | heap total=... used=... free=...`.
- Snapshots are printed at `boot`, `after_selftest` and `exit` (from
  `syscalls/process.rs::exit_process`). No diagnostic syscall or ABI change was
  added; diagnostics remain kernel-internal serial output.

### Boot-time self-test (`memory/selftest/`)

`memory::selftest::run()` runs in `kernel_main` after `arch::syscall::init()`
(EFER.NXE enabled) and before `process::start()`. It prints
`MEM_SELFTEST_OK` on success, or `MEM_SELFTEST_FAIL <check>` and exits QEMU
with the failure code on the first violation.

Phases:

1. **Frames** (`selftest/frames.rs`): allocation alignment and zeroing, free
   count and counter accounting, dirty-frame reuse zeroing, double-free
   rejection (`DoubleFree`), unaligned (`Unaligned`), low-memory (`Reserved`)
   and out-of-range (`OutOfRange`) rejection with counters, exhaustion of every
   free frame, allocation failure while exhausted and failure counter,
   zeroing on sole-frame reuse, fragmentation (two non-adjacent free frames),
   contiguous boundary rejections (`0`, `> MAX_FRAMES`, `> free`, fragmented
   pair), contiguous single-frame reservation, and contiguous adjacent-pair
   reservation at the lower physical address.
2. **Isolation and permissions** (`selftest/paging.rs`): two address spaces
   share kernel supervisor mappings without user exposure, map the same VA to
   distinct leaf frames with different permissions (RW+NX vs RO+NX), verify
   content isolation, exercise protect transitions (RX, RO+NX, no-access),
   unmap only the target space's leaf, verify shared kernel paths refuse
   `protect_page`/`unmap_page`/`map_page`, reject absent/unaligned/out-of-range
   operations, and verify teardown leaves shared kernel mappings intact with
   exact frame accounting.
3. **Rollback under real exhaustion** (`selftest/paging.rs`): with only two
   free frames, `map_page` fails to build three tables, frees the two it
   created and clears PML4 slot 0; `map_new_page` frees its leaf and the
   created table; with three free frames the mapping succeeds and consumes
   exactly three table frames; permission transitions and unmap are checked;
   `destroy_space` frees the four table/root frames.
4. **Lifecycle stress** (`selftest/paging.rs`): 16 rounds of address-space
   create, map two pages, write/read round-trip, alternating full teardown and
   explicit unmap+free+teardown, with the free-frame count restored exactly
   after every round.

The self-test drains the allocator into a temporary heap `Vec` to reach true
exhaustion; the `Vec` is released before the self-test returns, so the
`after_selftest` heap snapshot is back to zero used bytes and the frame
counts match the `boot` baseline. Rejection counters intentionally retain the
negative-path counts (`double_free=1`, `invalid_free=3`, `contig_fail=4`,
and `alloc_fail=4` from the drain-loop termination, explicit exhaustion check
and the two rollback failures).

### User-mode stress suite (`conformance_mem.c`)

`Apps/hello.exe` now also links `conformance_mem.c`, called from
`run_conformance()`:

- `check_memory_churn`: 24 rounds of 16-page `VirtualAlloc`/`VirtualFree`
  with zero-fill verification and first/last-byte content round-trips, plus an
  8-region overlapping batch checking distinct bases, preserved content and
  reverse-order release.
- `check_thread_churn`: 12 sequential and 2x4 batched `CreateThread` with
  64 KiB stacks; each thread touches its stack/parameter, exits, and is waited
  and closed, verifying thread creation/exit/wait/close repeatedly.
- `check_process_churn`: 6 child `CreateProcessA`/wait/close cycles while the
  parent holds a live 16 KiB allocation, verifying the child's address-space
  teardown does not disturb the parent's mapping.

It prints `MEM_STRESS_OK` when no check adds a failure and `MEM_STRESS_FAIL`
otherwise; individual failures still go through `fail()` (`CONFORM_FAIL`).
`xtask` now requires `MEM_SELFTEST_OK` and `MEM_STRESS_OK` and rejects
`MEM_SELFTEST_FAIL` and `MEM_STRESS_FAIL`.

## API and architecture mapping

No syscall, NTSTATUS or Win32 API contract changed. Existing mappings:

| Target | Kernel primitive / module |
| --- | --- |
| Frame alloc/free/rejection | `memory/frame.rs`: `alloc_frame`, `free_frame -> Result<(), FreeError>`, `reserve_contiguous`, `stats` |
| Page map/protect/unmap | `memory/paging.rs`: `AddressSpace::{map_page, map_new_page, protect_page, unmap_page}` with `USER_LIMIT` and `walk_user_leaf` guards |
| Address-space teardown | `memory/teardown.rs::destroy_space` |
| Heap accounting | `memory/heap.rs::{init, stats}` |
| Leak snapshot | `memory/mod.rs::{snapshot, print_snapshot}` with `frame::stats` and `heap::stats` |
| Boot invariant test | `memory/selftest/{mod,frames,paging}.rs`, invoked from `kernel/src/main.rs` after `arch::syscall::init()` |
| User memory stress | `NtAllocateVirtualMemory`/`NtFreeVirtualMemory` via `VirtualAlloc`/`VirtualFree`, `NtCreateThread`/`NtExitThread` via `CreateThread`/`ExitThread`, `NtCreateProcess` via `CreateProcessA` |

User pointers and inputs continue to be validated by the existing syscall
boundary checks; the new code only adds kernel-internal tests, counters and
failure-path cleanup. No user-to-kernel copy was added.

## Verification

Run on branch `task-10-memory-invariants` at code commits `72b2a2a` /
`303648a`:

- `cargo run -p xtask -- lint`: `[lint] checked 133 source files: OK`.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none`: 0 warnings,
  0 errors.
- `cargo check -p ntdll -p kernel32 --target x86_64-pc-windows-msvc`:
  0 warnings, 0 errors (removed the pre-existing unused `shakilla_abi::*`
  import in `kernel32/src/events.rs`).
- `cargo run -p xtask -- test` (BIOS) and `-- test --firmware uefi`:
  both exit 0 with QEMU exit code 33, all required markers including
  `MEM_SELFTEST_OK` and `MEM_STRESS_OK`, plus `CONFORM_ALL_OK`,
  `LIFECYCLE_OK`, `USER_EXIT_OK`.

Observed snapshots (`verify-bios.log`, `verify-uefi.log` under
`E:\opencode\tmp\task10\`, temporary):

| Firmware | Tag | total | free | used | peak | heap used/free |
| --- | --- | --- | --- | --- | --- | --- |
| BIOS | boot | 62319 | 54108 | 8211 | 8211 | 0 / 33554432 |
| BIOS | after_selftest | 62319 | 54108 | 8211 | 62319 | 0 / 33554432 |
| BIOS | exit | 62319 | 51398 | 10921 | 62319 | 8450144 / 25104288 |
| UEFI | boot | 60860 | 52649 | 8211 | 8211 | 0 / 33554432 |
| UEFI | after_selftest | 60860 | 52649 | 8211 | 60860 | 0 / 33554432 |
| UEFI | exit | 60860 | 49939 | 10921 | 60860 | 8450144 / 25104288 |

The `peak` values after the self-test come from the deliberate exhaustion
phase (the free-frame pool was drained to zero), not from a workload peak.
The self-test restored exact `free`/`used` counts before user mode started.

## Measured baseline and limitations for TASK-14

- **Frame allocator:** fixed bitmap for 64 GiB (16,777,216 frames) using two
  2 MiB BSS bitmaps (4 MiB total). Allocation scans 64-frame words round-robin;
  `reserve_contiguous` is a linear scan from frame 0 that marks frames one at a
  time (no order lists, frame pools or buddy metadata). Only 4 KiB frames.
  Physically usable memory in the 256 MiB QEMU target is 243.4 MiB (BIOS,
  62,319 frames) / 237.7 MiB (UEFI, 60,860 frames); boot consumes 8,211 frames
  (32.1 MiB, dominated by the 32 MiB heap).
- **Kernel heap:** fixed 32 MiB `linked_list_allocator::LockedHeap`, no growth,
  no per-call failure return (global Rust allocation failure aborts), only
  coarse `used/free/total` counters. Exit snapshot shows 8,450,144 bytes used
  and 25,104,288 bytes free after the full conformance and stress workload.
- **Virtual memory:** no VMA/region metadata; `VirtualAlloc` only supports
  `MEM_RESERVE | MEM_COMMIT`, records per-allocation entries, searches
  `0x7000_0000..0x7F00_0000` at 64 KiB granularity for base 0, caps each call
  at 256 MiB and rejects `MEM_DECOMMIT`. There is no user `VirtualProtect`
  syscall, no demand paging, no copy-on-write, no shared memory sections, no
  swap and no huge pages. Pages are mapped and zeroed eagerly by `alloc_frame`.
- **Page faults:** no fixup or demand-zero handler; kernel faults are fatal.
  User exceptions are handled through VEH, but a fault does not allocate or
  grow any mapping. TASK-14 must add fault handling on top of the verified
  `map_page` invariant (no partial tables on failure).
- **Page-table lifetime:** intermediate tables are freed only on `map_page`
  rollback or `destroy_space`, not when the last leaf under them is unmapped.
  Teardown frees only private `PAGE_USER` PML4 slots 0..511; shared supervisor
  entries are never modified. No per-frame reference counts or memory
  accounting per process, no 5-level paging, no SMP TLB shootdown (local
  `invlpg` only; cross-core protocol is TASK-13).
- **Process/thread reclamation:** exited thread stacks and TEB frames are not
  reclaimed until process teardown (`NtExitThread` only marks the thread
  Exited); zombie processes release address spaces, modules, allocations and
  handles in `syscalls/reap.rs` after the next CR3 switch. The stress suite
  bounds thread count and stack size accordingly.
- **Diagnostics:** counters are global kernel-wide and serial-only; there is no
  user-visible query syscall and no historical sampling beyond boot,
  `after_selftest` and `exit`.
