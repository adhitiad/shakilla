# TASK-05 Syscall Boundary and User-Memory Safety Audit

- Date: 2026-12-21
- Repository: `adhitiad/shakilla`
- Branch: `task-05-syscall-boundary-audit` (based on `992da7e`, the tip of
  `task-03-windows-compatibility-contract` at the time this branch started)
- Scope: all 29 syscall dispatch arms (SSN `0x00..0x1C`), the shared
  validation helpers (`syscalls/user.rs`, `win/handles.rs`,
  `memory/paging.rs`), the syscall entry/exit path
  (`arch/syscall.rs`, `syscalls/mod.rs` dispatch) and the scheduler/wait
  interaction they feed.
- Nature: code audit plus local BIOS/UEFI verification runs. The fixes in
  this audit are kernel changes and follow the PR merge gate.
- Design note: [task-05-syscall-boundary-audit.md](../processing/task-05-syscall-boundary-audit.md)
- Task: [TASK-05](../in-progress/TASK-05-syscall-boundary-and-user-memory-audit.md)

## Executive summary

The boundary is structurally sound: every user pointer flows through
`user::check_range` (USER_LIMIT, checked arithmetic, per-page `query` with
the user-bit and optional writable-bit requirement), handles are guarded
against underflow/out-of-range, and allocation failures roll back. The audit
found one unchecked-dereference class (registry `UNICODE_STRING` buffers),
one ABI decoding defect that silently broke console/file I/O after deep
stack usage (T5-13, pre-existing on `main` and masked by a test-contract
gap), several failure paths that left inconsistent kernel state, unbounded
per-process resources, and weak VEH handler validation. All are fixed except
the multi-object wake defect, which is already tracked as K1 (TASK-06).

## Findings

### T5-01 — Registry syscalls read user buffers without range validation (fixed)
- Evidence: `create_key`, `set_value_key`, `query_value_key` read the
  UNICODE_STRING `Buffer` field and then read up to 512 bytes through raw
  `AddressSpace::read_u16(...).unwrap_or(0)`. Raw reads enforce only
  page-table presence; `query()` also resolves supervisor mappings (direct
  map, kernel image), so a user-controlled buffer pointer could make the
  kernel read kernel memory into the registry store. `files.rs::read_wstr`
  already used the correct pattern.
- Fix: new `user::read_wstr` validates `[va, va + 2*units)` with
  `check_range` before reading and propagates `STATUS_ACCESS_VIOLATION`
  instead of substituting zeros; all three registry syscalls use it.
- Violates the acceptance criterion "no syscall can dereference an unchecked
  user pointer" before the fix.

### T5-02 — NTSTATUS delivery and the VEH context restoration (completed)
- The root cause of user mode never seeing NTSTATUS on immediate returns
  (RAX = SSN) was fixed by TASK-03 (commit `9205039`). TASK-05 completes the
  contract: `exception_complete` restores the full user context (including
  RAX) and returns the new `Outcome::Frame` variant so dispatch does not
  overwrite the restored user RAX with a status value.
- Coordination note: the `Outcome::Frame` variant was accidentally swept
  into the TASK-03 branch commit `e11b802` without its dispatch arm (which
  broke the build); commit `992da7e` reverted the sweep. This branch
  re-applies both halves together.

### T5-03 — Unchecked stack-size round-up in `NtCreateThread` (fixed)
- Evidence: `(stack_size + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)` wrapped for
  user-controlled `stack_size` near `u64::MAX`. The slot address computation
  (`(idx+1) * 1 MiB`, TEB pool offset) was also unchecked.
- Fix: `checked_add`/`checked_mul`; overflow returns `STATUS_INVALID_PARAMETER`
  or `STATUS_NO_MEMORY`.

### T5-04 — Failure paths left inconsistent kernel state (fixed)
- `create_thread`: stack/TEB pages leaked when a later step failed, and a
  failed output write could leave a schedulable thread the caller never
  received a handle for. New order: prepare everything, write both output
  parameters, then commit; every failure rolls mappings back
  (`memory::unmap_and_free`, now `pub(crate)`) and removes the handle.
- `create_event`, `create_key`, `create_file` (both branches): a failed
  handle-output write left a live object in the table; now `ht::remove`
  runs before returning the error. Bounded registry/writable-FS entries
  remain (documented: reopenable and capped).
- `create_process`: output pointers are validated up front; if a write
  still fails, the new process is made inert (threads marked Exited, caller's
  handle entry removed) instead of running orphaned. Process-object cleanup
  itself stays with TASK-06.

### T5-05 — Unbounded per-process resources (fixed)
- Handle table, TLS slots and the process table could each be grown without
  limit by one process (kernel-heap exhaustion). Caps: `MAX_HANDLES` 16384
  (enforced in `ht::allocate`, which now returns `Option`), `MAX_TLS_SLOTS`
  256, `MAX_PROCESSES` 64. Exhaustion returns `STATUS_NO_MEMORY`. Thread
  count stays bounded by the TEB-pool boundary and the new stack-collision
  check.

### T5-06 — VEH handler registration accepted arbitrary addresses (fixed)
- The dispatcher loads the handler address into RIP; any user VA was
  accepted, so a garbage handler caused repeated user-mode faults, and the
  dispatch path had no re-entrancy guard (livelock risk). Fixes: handler
  must lie inside a loaded module image; a fault while an exception is
  already being dispatched is fatal. `NtAddVectoredExceptionHandler` now
  returns `STATUS_SUCCESS` instead of the handler address as an NTSTATUS
  (64-bit addresses truncate; deviation D8 resolved).

### T5-07 — check_range/copy TOCTOU window (documented, not exploitable today)
- Validation and copy are separate steps. With the cooperative,
  syscall-bound scheduler no other thread runs inside a syscall, so the
  window cannot be exercised today. When TASK-13 timer preemption lands, the
  assumption must be revisited. Documented on `check_range`.

### T5-08 — `NtTerminateProcessEx` had no handle ownership check (fixed)
- The target was found by scanning all processes by handle value, so any
  `0x200+` value could terminate any process. The handle must now resolve
  through the caller's own handle table to `Handle::Process(index)`, and the
  process at that index must still carry that handle value.

### T5-09 — `read_stdin` rejected zero length while other read paths accept it (fixed)
- Zero-length reads now succeed immediately with zero bytes on the stdin
  path too, matching the documented Win32 behaviour.

### T5-10 — Registry syscalls wrote an IOSB into the wrong argument slot (fixed)
- `NtCreateKey` wrote an IOSB to `rdx` (its contract has no IOSB; `rdx` is
  `ACCESS_MASK`) and `NtSetValueKey`/`NtQueryValueKey` wrote to `rdx`, which
  is the caller's `PUNICODE_STRING` — corrupting memory the kernel had just
  read. `create_key`/`set_value_key` no longer write an IOSB;
  `query_value_key` writes the byte count to its `PULONG ResultLength`
  argument and the value through one validated `write_bytes`.

### T5-11 — Thread stack slots could silently overwrite live mappings (fixed)
- Stack slots are 1 MiB-granular but requested stacks reach 16 MiB, and
  enough threads reach the main stack/TEB region; `map_page` overwrites an
  existing leaf entry without complaint. `create_thread` now rejects
  stacks/TEB pages whose range is not free (`STATUS_CONFLICTING_ADDRESSES`).
  The silent-overwrite behaviour of `map_page` itself stays: the loader
  relies on it for fresh address spaces. The conflict window is not cheaply
  unit-testable (it needs 250+ threads or pool exhaustion), so this fix has
  no dedicated runtime check.

### T5-12 — Blocking multi-object waits never wake (deferred — tracked as K1)
- `sched::wake_handle` matches only `WaitObject.handle` and ignores the
  `handles` array, so a thread blocked in `NtWaitForMultipleObjects` is
  never woken by `SetEvent`/thread exit; with no other runnable thread the
  run ends via `exit_process(0)` — a clean-looking `USER_EXIT_OK` + exit 33.
  TASK-03 already recorded this as known defect K1 owned by TASK-06; this
  task documents it and deliberately does not test the blocking path (same
  decision as the conformance suite). Not a user-memory boundary defect.

### T5-13 — 32-bit stack arguments read as 64-bit (fixed; pre-existing on `main`)
- Evidence (diagnostic run, temporary kernel prints): after the conformance
  suite, `NtWriteFile`/`NtReadFile` decoded `Length` as `0x1_0000_0013`,
  `0x1_0000_0009`, `0x1_0000_000e`, … — the low 32 bits are the true string
  lengths (19, 9, 14, …) and the high 32 bits are stale stack garbage (the
  `1` from `g_failures == 0`). `stack_arg` read full 64-bit slots for
  parameters the stub signatures declare as `ULONG`/`DWORD`; the x64
  convention leaves the upper half undefined. While the stack padding was
  zero (fresh zeroed pages) the bug was latent; the conformance suite's
  deeper stack usage left non-zero padding, every `Length` exceeded 16 MiB,
  and all `WriteFile`/`ReadFile` calls after the suite failed with
  `STATUS_INVALID_PARAMETER` — silently (the Win32 wrapper sets last error;
  `print()` ignores it). The stdin scenario vanished: no `STDIN_READY`,
  no `STDIN_OK`, yet `USER_EXIT_OK` + exit 33 kept the test green because
  `STDIN_OK` is not in `REQUIRED_MARKERS`.
- Pre-existing: the CI serial log of base commit `992da7e` (task-03 branch,
  without any TASK-05 change) shows the same missing stdin markers.
- Fix: `user::stack_arg_u32` masks 32-bit stack parameters; applied to
  `NtWriteFile`/`NtReadFile` `Length` (all three paths), registry
  `DataLength`/`BufferLength`, and the already-correct `as u32` sites
  (allocation type/protect, share access/disposition, info classes, thread
  creation flags) for an explicit contract. Verified: `STDIN_READY`/
  `STDIN_OK` restored on BIOS and UEFI.

### T5-14 — Redundant double scheduling after `block()` (observation, deferred)
- `block()` schedules via `schedule_inner`, and dispatch then calls
  `schedule()` again for the handler's `Outcome::Scheduled`. Harmless today
  (the loaded thread is briefly marked Ready and reloaded, or another Ready
  thread runs first) but wasteful and order-surprising. Cleanup belongs with
  the wait-lifecycle work (TASK-06).

## Test-contract gap (recommendation, not fixed here)

`STDIN_OK` is not part of `REQUIRED_MARKERS`, which is exactly why T5-13
could keep CI green while the stdin scenario was broken. Recommendation
(owner: TASK-08 / repository owner decision): add `STDIN_OK` to
`REQUIRED_MARKERS` so the stdin contract is enforced like the others. Not
changed in this task because the test contract is owned by TASK-08.

## New conformance checks (TASK-05 additions)

`conformance_fs.c::check_user_buffer_boundaries` (run inside
`check_conformance_files`):

- `readfile_null_buffer`, `readfile_unmapped_buffer`,
  `readfile_readonly_buffer` — `STATUS_ACCESS_VIOLATION` → Win32 998.
- `readfile_crosspage_buffer/length/content`, `readfile_unaligned_buffer/
  length` — positive: the kernel copies page-by-page, byte-wise.
- `writefile_unmapped_buffer`, `writefile_writable_unmapped_buffer` — 998
  for console and writable-file sources.

`conformance_fs.c` also covers the canonical-hole rejection:

- `readfile_kernel_address` — a kernel-half address (`0xFFFF800000001000`)
  is rejected by `check_range`'s USER_LIMIT test → 998.

`conformance.c::check_virtual_memory`:

- `valloc_unaligned_base` — explicit base `0x1234` → 87.
- `valloc_size_overflow` — `SIZE_T` maximum size → 87 (checked before
  rounding).
- `valloc_occupied_base` — explicit base overlapping a live mapping →
  `STATUS_CONFLICTING_ADDRESSES` → 487.

These double as T5-02/T5-13 regression tests: every `expect_false` only
passes when the NTSTATUS actually reaches user mode and the decoded length
is the requested one.

## Verification

- `cargo run -p xtask -- test` (BIOS) and `--firmware uefi` (UEFI), WSL QEMU
  path, on this branch: all required markers present including
  `WAIT_MULTI_OK`, `CONFORM_ALL_OK` (117 TASK-03 checks plus the TASK-05
  boundary checks above), `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK`; QEMU
  exit code 33; "test passed" on both firmwares.
- `cargo run -p xtask -- lint`: OK.
- Diagnostic runs used temporary kernel prints (`WF_DIAG`, `RF_DIAG`,
  `RS_DIAG`, `BLOCK_DIAG`, `SCHED_END_DIAG`, `TERM_DIAG`) and a temporary
  `hello.c` probe; all were removed before the final verification runs.

## Conclusion

The syscall boundary now validates every user pointer and length before use,
decodes 32-bit stack arguments per their declared type, bounds per-process
resources, and fails cleanly without leaking handles, mappings or orphan
threads. One pre-existing silent-I/O regression (T5-13) was found, fixed and
covered by the conformance suite. K1 (blocking multi-object wake) remains
open under TASK-06, and the `STDIN_OK` contract gap is recommended for
TASK-08. No task is marked Done on the strength of this audit alone.