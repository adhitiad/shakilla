# 2026-12-23 TASK-10 Memory-Management Invariants Audit

- Branch: `task-10-memory-invariants` (based on `f5f9349`)
- Code commits inspected: `72b2a2a` (counters, paging/teardown hardening,
  selftest, stress suite, markers) and `303648a` (unmap free-result handling,
  exit snapshot)
- Scope: TASK-10 acceptance criteria — allocator/page-table invariants,
  allocation-failure rollback, permission/isolation checks, address-space
  teardown, lifecycle stress, leak diagnostics and measured TASK-14 baseline.
- Nature: implementation hardening plus boot and user-mode verification. No
  syscall or Win32 ABI contract changed.

## Findings and fixes

1. **Silent invalid frees (confirmed defect, fixed).** `free_frame` returned
   `()` and ignored unaligned, reserved, out-of-range and already-free frames,
   and the allocator had no counters. Fixed with the `usable` bitmap,
   `free_frame(pa) -> Result<(), FreeError>` (`Unaligned`, `OutOfRange`, `Reserved`,
   `DoubleFree`), `FrameStats` and rejection counters. Verified by the boot
   self-test (`double_free=1`, `invalid_free=3` retained as expected
   negative-path counts with free count unchanged).
2. **Partial-map table leak under pressure (confirmed defect, fixed).**
   `map_page` allocated intermediate tables in sequence and returned `Err(())`
   on the first failed allocation without freeing earlier tables. Fixed by
   tracking created tables/parent entries and rolling them back in reverse
   order; `map_new_page` frees its leaf on failure. Verified under real frame
   exhaustion (only two free frames: no tables or PML4 entry left behind;
   with three free frames the mapping succeeds and consumes exactly three).
3. **Shared kernel mappings could be walked by `protect_page`/`unmap_page`
   (confirmed risk, fixed).** Both functions followed any present chain,
   including supervisor entries copied from the kernel PML4. `walk_user_leaf`
   now rejects absent, supervisor or huge intermediate entries, and address
   range checks reject `va >= USER_LIMIT`. Verified: protect/unmap/map against
   the shared direct map fails and leaves the kernel mapping intact; a private
   supervisor `PAGE_NOACCESS` leaf is still unmappable.
4. **Teardown left shared PML4 copies before freeing the root (hardening,
   fixed).** `destroy_space` now clears each slot before freeing its child
   subtree and clears all 512 root entries (including shared supervisor copies)
   before releasing the root; shared tables themselves are never modified.
   Verified by exact frame accounting and intact shared mappings after
   teardown.
5. **No exhaustion/fragmentation/contiguous boundary tests (coverage gap,
   fixed).** Added boot-time `memory::selftest` phases covering allocation
   alignment/zeroing, dirty-frame reuse zeroing, full exhaustion, fragmentation,
   contiguous rejections (`0`, `> MAX_FRAMES`, `> free`, non-adjacent pair),
   contiguous success at the lower PA, permission transitions, isolation,
   rollback and 16 lifecycle rounds. All phases restore the exact baseline
   free-frame count.
6. **No leak counters or snapshots (coverage gap, fixed).** Added
   `FrameStats`/`HeapStats` snapshots printed as `[mem]` lines at `boot`,
   `after_selftest` and `exit`. `after_selftest` shows zero heap used and frame
   counts equal to boot; `exit` reports 10,921 used frames (42.7 MiB) and
   8,450,144 heap bytes used.
7. **Pre-existing userland warning (hygiene, fixed).** Removed the unused
   `use shakilla_abi::*;` import in `crates/wincompat/kernel32/src/events.rs`;
   `ntdll` and `kernel32` now check with 0 warnings.

## Verification evidence

Commands executed on the code commits above:

- `cargo run -p xtask -- lint` → `[lint] checked 133 source files: OK`.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` → 0 warnings,
  0 errors.
- `cargo check -p ntdll -p kernel32 --target x86_64-pc-windows-msvc` →
  0 warnings, 0 errors.
- `cargo run -p xtask -- test` (BIOS) → QEMU exit code 33, all required
  markers present, including `MEM_SELFTEST_OK`, `MEM_STRESS_OK`,
  `CONFORM_ALL_OK`, `LIFECYCLE_OK`, `USER_EXIT_OK`.
- `cargo run -p xtask -- test --firmware uefi` → QEMU exit code 33, all
  required markers present.

Serial snapshot summary (temporary logs:
`E:\opencode\tmp\task10\verify-bios.log` and `verify-uefi.log`):

| Firmware | Tag | total | free | used | peak | heap used/free |
| --- | --- | --- | --- | --- | --- | --- |
| BIOS | boot | 62319 | 54108 | 8211 | 8211 | 0 / 33554432 |
| BIOS | after_selftest | 62319 | 54108 | 8211 | 62319 | 0 / 33554432 |
| BIOS | exit | 62319 | 51398 | 10921 | 62319 | 8450144 / 25104288 |
| UEFI | boot | 60860 | 52649 | 8211 | 8211 | 0 / 33554432 |
| UEFI | after_selftest | 60860 | 52649 | 8211 | 60860 | 0 / 33554432 |
| UEFI | exit | 60860 | 49939 | 10921 | 60860 | 8450144 / 25104288 |

`peak` after the self-test is the deliberate exhaustion phase; `free`/`used`
return to the exact boot baseline before user mode. Negative-path counters
(`alloc_fail=4`, `double_free=1`, `invalid_free=3`, `contig_fail=4`) are the
expected residue of self-test checks and never affect baseline accounting.

## Baseline limits handed to TASK-14

- Fixed 64 GiB bitmap pair (4 MiB BSS, 4 KiB frames only), round-robin word
  scan, linear contiguous scan from frame 0.
- Fixed 32 MiB kernel heap with no growth and fatal global-allocation failure.
- No VMA/region metadata, demand paging, COW, shared memory, swap, huge pages,
  `MEM_DECOMMIT` or user `VirtualProtect`; kernel page faults are fatal.
- Intermediate tables are freed only on rollback/teardown, not on last-leaf
  unmap; exited thread stacks/TEBs wait for process teardown; no per-process
  memory accounting; local `invlpg` only (SMP TLB shootdown gated on TASK-13).
- Diagnostics are global serial counters at boot, after self-test and at exit.

## Status

TASK-10 acceptance criteria pass on both firmwares. Confidence: high for the
tested QEMU 256 MiB single-CPU baseline; multi-core behavior and the listed
TASK-14 features remain unverified by design.
