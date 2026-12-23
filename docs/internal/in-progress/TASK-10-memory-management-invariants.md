# TASK-10 — Memory-Management Invariants and Stress Tests

- Priority: P1
- Status: Implemented and verified (BIOS + UEFI); awaiting PR review and merge
- Audit: A-10
- Depends on: TASK-05
- Branch: `task-10-memory-invariants`
- Design note: [task-10-memory-invariants.md](../processing/task-10-memory-invariants.md)

## Objective
Validate physical frame allocation, page-table ownership, address-space isolation, and mapping teardown under normal and adversarial workloads.

## Scope
- Define invariants for frame ownership, zeroing, reserved regions, page-table lifetime, and user/kernel mapping permissions.
- Review allocation failure and partial-map rollback.
- Test address-space creation/destruction and repeated process lifecycles.
- Verify no user mapping can expose supervisor pages or bypass NX/write protections.
- Measure memory use and detect leaks under stress.
- Establish the safe baseline invariants that TASK-14 will extend into VM regions, fault handling, demand-zero and memory accounting.

## Progress note (2026-12-23, TASK-10 implementation)

Implemented on branch `task-10-memory-invariants` in code commits `72b2a2a`
and `303648a`; full design and invariant mapping are in
[the design note](../processing/task-10-memory-invariants.md) and the
maintained invariant/baseline reference is
[docs/internal/subsystems/memory.md](../subsystems/memory.md).

- **Frame allocator invariants:** `usable` bitmap distinguishes bootloader
  usable frames from reserved regions; `free_frame` returns
  `Result<(), FreeError>` (`Unaligned`, `OutOfRange`, `Reserved`, `DoubleFree`)
  and counts rejections without changing free counts; `reserve_contiguous`
  rejects zero/oversized/over-free/fragmented requests; `FrameStats` exposes
  capacity, peak, allocation, failure, free and rejection counters. Zeroing is
  guaranteed by `alloc_frame` (verified on dirty-frame reuse).
- **Paging and rollback:** `map_page` rejects addresses at/above `USER_LIMIT`,
  strips `PAGE_HUGE` from leaf flags, tracks intermediate tables it created and
  frees/clears them in reverse order on allocation failure; `map_new_page`
  frees its leaf on failure. `walk_user_leaf` refuses supervisor/huge
  intermediate entries; `protect_page`/`unmap_page` refuse shared kernel
  mappings, while still unmapping owned supervisor `PAGE_NOACCESS` leaves.
- **Teardown:** `destroy_space` clears PML4 slot entries before freeing child
  tables, clears all root entries (including shared supervisor copies) before
  freeing the root, and never modifies shared kernel tables. Teardown frees
  private user leaves/tables/root and leaves shared kernel mappings intact.
- **Diagnostics:** `memory::snapshot()` / `memory::print_snapshot(tag)` emit
  `[mem] <tag> frames total=... free=... used=... peak=... alloc_ok=...
  alloc_fail=... free_ok=... double_free=... invalid_free=... contig_ok=...
  contig_fail=... | heap total=... used=... free=...` at `boot`,
  `after_selftest` and `exit`. No diagnostic syscall was added.
- **Boot self-test:** `memory::selftest::run()` runs after
  `arch::syscall::init()` (EFER.NXE) and before `process::start()`; it covers
  frame ownership/rejections/zeroing/exhaustion, fragmentation, contiguous
  boundaries, permissions/isolation, rollback under real exhaustion, teardown
  safety and 16 address-space lifecycle rounds, restoring the exact baseline
  frame count. Prints `MEM_SELFTEST_OK` or `MEM_SELFTEST_FAIL <check>`.
- **User-mode stress:** new `userland/samples/conformance_mem.c` (linked into
  `Apps/hello.exe`) exercises VirtualAlloc/VirtualFree churn with zero-fill and
  content checks, small-stack thread create/wait/close cycles and child
  process create/wait/close cycles with live parent allocations; prints
  `MEM_STRESS_OK` / `MEM_STRESS_FAIL`.
- **Test harness:** `xtask` now requires `MEM_SELFTEST_OK` and
  `MEM_STRESS_OK` and rejects `MEM_SELFTEST_FAIL` and `MEM_STRESS_FAIL`.
  Removed a pre-existing unused import in `kernel32/src/events.rs` so
  userland DLL checks also build with 0 warnings.

### Verification evidence

- `cargo run -p xtask -- lint`: `[lint] checked 133 source files: OK`.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none`: 0 warnings,
  0 errors.
- `cargo check -p ntdll -p kernel32 --target x86_64-pc-windows-msvc`:
  0 warnings, 0 errors.
- `cargo run -p xtask -- test` (BIOS): QEMU exit code 33, all required markers
  present including `MEM_SELFTEST_OK`, `MEM_STRESS_OK`, `CONFORM_ALL_OK`,
  `LIFECYCLE_OK`, `USER_EXIT_OK`.
- `cargo run -p xtask -- test --firmware uefi`: QEMU exit code 33, all markers
  present.
- Serial snapshots (logs under `E:\opencode\tmp\task10\verify-*.log`,
  temporary):

| Firmware | Tag | total | free | used | peak | heap used/free |
| --- | --- | --- | --- | --- | --- | --- |
| BIOS | boot | 62319 | 54108 | 8211 | 8211 | 0 / 33554432 |
| BIOS | after_selftest | 62319 | 54108 | 8211 | 62319 | 0 / 33554432 |
| BIOS | exit | 62319 | 51398 | 10921 | 62319 | 8450144 / 25104288 |
| UEFI | boot | 60860 | 52649 | 8211 | 8211 | 0 / 33554432 |
| UEFI | after_selftest | 60860 | 52649 | 8211 | 60860 | 0 / 33554432 |
| UEFI | exit | 60860 | 49939 | 10921 | 60860 | 8450144 / 25104288 |

The `peak` values after the self-test are from the deliberate exhaustion
phase; `free`/`used` return exactly to the boot baseline before user mode.

### Baseline recorded for TASK-14

- 64 GiB fixed bitmap pair (4 MiB BSS, 4 KiB frames only), round-robin word
  scan and linear contiguous scan from frame 0.
- 243.4 MiB usable RAM on BIOS (62,319 frames) / 237.7 MiB on UEFI (60,860
  frames); boot uses 8,211 frames (32.1 MiB, dominated by the fixed 32 MiB
  `linked_list_allocator::LockedHeap`); exit workload uses 10,921 frames
  (42.7 MiB) and 8,450,144 heap bytes.
- No VMA/region metadata, demand paging, copy-on-write, swap, huge pages,
  `MEM_DECOMMIT` or user `VirtualProtect`; kernel page faults are fatal.
- Intermediate tables are freed only on rollback/teardown, not on last-leaf
  unmap; exited thread stacks/TEBs are reclaimed only at process teardown; no
  per-process memory accounting or cross-core TLB shootdown (TASK-13).

## Checklist
- [x] Document allocator and page-table invariants.
- [x] Test frame allocate/free, double-free rejection, zeroing, and exhaustion.
- [x] Test contiguous allocation boundaries and fragmentation.
- [x] Test map/protect/unmap and partial failure rollback.
- [x] Test user/supervisor, writable/read-only, and NX permissions.
- [x] Test address-space isolation and teardown.
- [x] Stress repeated process/thread create-exit cycles.
- [x] Add leak counters or diagnostic snapshots.
- [x] Record the current allocator, heap-capacity and page-fault limitations so TASK-14 has a measured baseline.
- [x] Run lint and BIOS/UEFI QEMU tests.

## Acceptance criteria
Memory invariants hold under tests; allocation failures return controlled errors; address-space teardown releases owned resources without freeing shared kernel mappings.

## Out of scope
Advanced VM region/backing policy, demand paging, swap and huge pages are scoped to TASK-14. Cross-core TLB shootdown and SMP reclamation must use the protocol implemented and verified by TASK-13.
