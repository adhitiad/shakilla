# TASK-05 Design Note — Syscall Boundary and User-Memory Safety Audit

- Task: [TASK-05](../in-progress/TASK-05-syscall-boundary-and-user-memory-audit.md)
- Audit: [A-05](../audit/2026-12-21-repository-baseline.md)
- Branch: `task-05-syscall-boundary-audit`
- Status: implemented and verified (BIOS + UEFI); findings record:
  [task05-syscall-boundary-audit.md](../audit/2026-12-21-task05-syscall-boundary-audit.md)

## Problem

A-05 requires proving that every syscall validates user pointers, lengths,
handles and output writes before touching kernel memory or state, with
negative tests for invalid inputs. The read-only review phase of this task
inventoried all 29 dispatch arms (SSN `0x00..0x1C`) and the shared validation
helpers (`syscalls/user.rs`, `win/handles.rs`, `memory/paging.rs`) and found
concrete boundary violations plus several failure-path and resource issues.

## Syscall-by-syscall argument and pointer inventory

Audit result for all 29 dispatch arms (SSN `0x00..0x1C`). "in/out" describes
user-memory access; every listed pointer passes `user::check_range` (plus
`read_wstr` for UNICODE_STRING buffers) before use.

| SSN | Name | User pointer args | Handles | Boundary notes |
| --- | --- | --- | --- | --- |
| `0x00` | `NtTerminateProcess` | — | process (CURRENT only) | no user memory |
| `0x01` | `NtWriteFile` | IOSB out, Buffer in, Length (u32) | file/std | both ranges checked; length masked + ≤16 MiB; 4 KiB chunks |
| `0x02` | `NtReadFile` | IOSB out, Buffer out, Length (u32) | file/std | buffer checked writable; length masked + ≤16 MiB |
| `0x03` | `NtClose` | — | any | table guards (`checked_sub`/`get`); std handles accepted |
| `0x04` | `NtAllocateVirtualMemory` | BaseAddress* in/out, RegionSize* in/out | process (CURRENT) | both checked writable; size/base validated; rollback on failure |
| `0x05` | `NtFreeVirtualMemory` | BaseAddress* in, RegionSize* in | process (CURRENT) | both checked writable; recorded-allocation lookup |
| `0x06` | `NtDelayExecution` | DelayInterval in | — | checked read; saturating deadline math |
| `0x07` | `NtQueryPerformanceCounter` | Counter out (nullable), Frequency out (nullable) | — | checked writable when non-null |
| `0x08` | `NtCreateThread` | ThreadHandle* out, ThreadId* out (nullable), StackSize (u64) | — | checked round-up; overlap rejected; full rollback |
| `0x09` | `NtExitThread` | — | — | no user memory |
| `0x0A` | `NtWaitForSingleObject` | Timeout in (nullable) | thread/event | timeout checked readable; table guards |
| `0x0B` | `NtCreateFile` | Handle* out, IOSB out, ObjectAttributes in, name UNICODE_STRING in | — | all checked; name read validated, ≤512 units |
| `0x0C` | `NtQueryInformationFile` | IOSB out, Buffer out | file | both checked writable; class validated |
| `0x0D` | `NtYieldExecution` | — | — | no user memory |
| `0x0E` | `NtTls` | ValueOrOutPointer out (alloc/get) | — | checked writable; 256-slot cap; defensive TLS length guards |
| `0x0F` | `NtCreateEvent` | EventHandle* out | — | checked writable; handle removed on write failure |
| `0x10` | `NtSetEvent` | — | event | table guards |
| `0x11` | `NtResetEvent` | — | event | table guards |
| `0x12` | `NtResumeThread` | — | thread | table guards; thread indices never invalidated |
| `0x13` | `NtWaitForMultipleObjects` | Handles[] in, Timeout in (nullable) | up to 64 | array checked (count*8 ≤ 512); per-handle checked reads; wake defect = K1 |
| `0x14` | `NtAddVectoredExceptionHandler` | — | — | handler must lie in a loaded module image |
| `0x15` | `NtRemoveVectoredExceptionHandler` | — | — | no user memory |
| `0x16` | `NtExceptionComplete` | — | — | restores user frame; `Outcome::Frame` |
| `0x17` | `NtCreateProcess` | ProcessHandle* out, ProcessId* out, ThreadHandle* out (nullable) | — | all validated up front; 64-process cap; inert on failure |
| `0x18` | `NtTerminateProcessEx` | — | process (caller's table) | ownership check; unreachable (no ntdll stub) |
| `0x19` | `NtQueryDirectoryFile` | Buffer out, IOSB out | writable file | checked writable; entry sizes bounded |
| `0x1A` | `NtCreateKey` | KeyHandle* out, ObjectAttributes in, name UNICODE_STRING in | — | OA + name checked; `read_wstr` validated |
| `0x1B` | `NtSetValueKey` | ValueName UNICODE_STRING in, Data in | registry | both checked + `read_wstr`; no IOSB |
| `0x1C` | `NtQueryValueKey` | ValueName in, Buffer out, ResultLength* out | registry | checked + `read_wstr` + single `write_bytes` |

## Findings and fix design

### T5-01 — Unchecked user-buffer reads in the registry syscalls (fixed)

`create_key`, `set_value_key` and `query_value_key` read the UNICODE_STRING
`Buffer` field from user memory and then read up to 512 bytes through raw
`AddressSpace::read_u16(...).unwrap_or(0)`. Raw reads only enforce
page-table presence — `query()` also resolves supervisor mappings (direct
map, kernel image) — so a user-controlled buffer pointer could make the
kernel read kernel memory into the registry store. `files.rs::read_wstr`
already showed the correct pattern.

Fix: new `user::read_wstr(space, va, units)` helper validates the whole
`[va, va + 2*units)` range with `check_range` before reading and propagates
`STATUS_ACCESS_VIOLATION` instead of silently substituting zeros. All three
registry syscalls use it; the `unwrap_or(0)` pattern is gone.

### T5-02 — NTSTATUS delivery and the VEH context restoration (completed)

The root cause of user mode never seeing NTSTATUS on immediate returns
(RAX = SSN) was fixed by TASK-03 (commit `9205039`): dispatch now writes the
live frame. TASK-05 completes the contract with the `Outcome::Frame` variant:
`exception_complete` restores the full user context (including RAX) and must
not have it overwritten by a status write, so CONTINUE_EXECUTION and
CONTINUE_SEARCH return `Outcome::Frame` and dispatch leaves the frame alone.
Note: the `Outcome::Frame` variant was accidentally swept into the TASK-03
branch commit `e11b802` without its dispatch arm (breaking the build); commit
`992da7e` reverted the sweep and this branch re-applies both halves together.

### T5-03 — Unchecked stack-size round-up in `NtCreateThread` (fixed)

`(stack_size + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)` wrapped for user-controlled
`stack_size` near `u64::MAX`. Fix: `checked_add`, `STATUS_INVALID_PARAMETER`
on overflow. The slot address computation (`(idx+1) * 1 MiB`, TEB pool offset)
is now checked arithmetic as well.

### T5-04 — Failure paths left inconsistent kernel state (fixed)

- `create_thread`: stack/TEB pages leaked when a later step failed, and a
  failed output write could leave a schedulable thread the caller never
  received a handle for. New order: map and prepare everything, write both
  output parameters, then commit (push thread, install handle). Every failure
  rolls mappings back via `memory::unmap_and_free` (now `pub(crate)`) and
  removes the allocated handle.
- `create_event`, `create_key`, `create_file` (both branches): a failed
  handle-output write left a live object in the table. Fix: `ht::remove`
  before returning the error. The bounded registry/writable-FS entries stay
  (documented: reopenable and capped).
- `create_process`: output pointers are validated up front (before any
  kernel state changes); if a write still fails (concurrent mapping change),
  the new process is made inert (threads marked Exited, caller's handle
  entry removed) instead of running orphaned. Process-object cleanup itself
  stays with TASK-06.

### T5-05 — Unbounded per-process resources (fixed)

Handle table (was unbounded `Vec` growth), TLS slots and the process table
could each be grown without limit by one process. Caps: `MAX_HANDLES`
(16384, enforced in `ht::allocate` which now returns `Option`),
`MAX_TLS_SLOTS` (256), `MAX_PROCESSES` (64). Exhaustion returns
`STATUS_NO_MEMORY`. Thread count stays bounded by the TEB-pool boundary
check and the new stack-collision check.

### T5-06 — VEH handler registration accepted arbitrary addresses (fixed)

The dispatcher loads the handler address into RIP; any user VA was accepted,
so a garbage handler caused repeated user-mode faults. The dispatch path also
had no re-entrancy guard. Fixes: handler must lie inside a loaded module
image (`LoadedModule::base + pe.size_of_image()`), and a fault while an
exception is already being dispatched is treated as fatal instead of
recursing. `NtAddVectoredExceptionHandler` now returns `STATUS_SUCCESS`
instead of the handler address as an NTSTATUS (64-bit addresses truncate;
`NtRemoveVectoredExceptionHandler` identifies the handler by its address
argument).

### T5-07 — check_range/copy TOCTOU window (documented, not exploitable today)

Validation and copy are separate steps. With the cooperative,
syscall-bound scheduler no other thread runs inside a syscall, so the window
cannot be exercised today. When TASK-13 timer preemption lands, the
assumption must be revisited (a concurrent `NtFreeVirtualMemory` could change
what the addresses resolve to mid-copy). Documented on `check_range`.

### T5-08 — `NtTerminateProcessEx` had no handle ownership check (fixed)

The target was found by scanning all processes by handle value, so any
`0x200+` value could terminate any process. Fix: the handle must resolve
through the caller's own handle table to `Handle::Process(index)` and the
process at that index must still carry that handle value.

### T5-09 — `read_stdin` rejected zero length while other read paths accept it (fixed)

Zero-length reads now succeed immediately with zero bytes on the stdin path
too, matching the documented Win32 behaviour and the other handlers.

### T5-10 — Registry syscalls wrote an IOSB into the wrong argument slot (fixed)

`NtCreateKey` wrote an IOSB to `rdx` (its contract has no IOSB; `rdx` is
`ACCESS_MASK`) and `NtSetValueKey`/`NtQueryValueKey` wrote to `rdx`, which
is the caller's `PUNICODE_STRING` — corrupting memory the kernel had just
read. Fixes: `create_key`/`set_value_key` no longer write an IOSB;
`query_value_key` writes the byte count to its `PULONG ResultLength`
argument (stack slot 6) and the value through one validated `write_bytes`.

### T5-11 — Thread stack slots could silently overwrite live mappings (fixed)

Stack slots are 1 MiB-granular but requested stacks reach 16 MiB, and enough
threads reach the main stack/TEB region; `map_page` overwrites an existing
leaf entry without complaint. Fix: `create_thread` rejects stacks/TEB pages
whose range is not free (`is_range_free` → `STATUS_CONFLICTING_ADDRESSES`).
The silent-overwrite behaviour of `map_page` itself stays: the loader relies
on it for fresh address spaces.

### T5-12 — Blocking multi-object waits never wake (deferred, tracked as K1)

`sched::wake_handle` matches only `WaitObject.handle` and ignores the
`handles` array, so a thread blocked in `NtWaitForMultipleObjects` is never
woken by `SetEvent`/thread exit; with no other runnable thread the run ends
via `exit_process(0)`. TASK-03 already recorded this as known defect **K1**
owned by TASK-06; this task documents it and deliberately does not test the
blocking path (same decision as the conformance suite). Not a user-memory
boundary defect, so out of TASK-05's acceptance criteria.

### T5-13 — 32-bit stack arguments decoded as 64-bit (fixed; found during verification)

The first post-fix BIOS run passed every required marker but produced no
`STDIN_READY`/`STDIN_OK` — and the same was true for the CI serial log of
the task-03 base commit, so the defect predated this branch. Temporary
kernel diagnostics showed `NtWriteFile`/`NtReadFile` decoding `Length` as
`0x1_0000_0013`-style values: the low 32 bits were the true string lengths,
the high 32 bits stale stack garbage (the `1` from `g_failures == 0`).
`stack_arg` read full 64-bit slots for `ULONG`/`DWORD` parameters; the x64
convention leaves the upper half of a narrower argument undefined. Zeroed
stack pages masked the bug until the conformance suite's deeper stack usage
left non-zero padding — then every `Length` exceeded 16 MiB and all
`WriteFile`/`ReadFile` calls after the suite failed silently (`STDIN_OK` is
not a required marker, so CI stayed green).

Fix: `user::stack_arg_u32` masks 32-bit stack parameters; applied to the I/O
`Length` arguments, registry lengths, and the already-correct `as u32` sites
for an explicit contract. Verified: `STDIN_READY`/`STDIN_OK` restored on
BIOS and UEFI. The test-contract gap (`STDIN_OK` not required) is
recommended for TASK-08; the redundant double scheduling observed around
`block()` is recorded as an observation for TASK-06 (audit T5-14).

## Negative tests (conformance suite additions)

TASK-03's conformance suite (`userland/samples/conformance*.{h,c}`, linked
into `Apps/hello.exe`, enforced via `CONFORM_ALL_OK`/`CONFORM_FAIL`) already
covers invalid handles, waits, events, TLS and allocation-type errors. TASK-05
adds the user-buffer boundary checks it did not cover:

- `ReadFile` with NULL, unmapped and read-only destination buffers
  (`STATUS_ACCESS_VIOLATION` → Win32 error 998).
- `ReadFile` across a page boundary and at an unaligned address (positive:
  the kernel copies page-by-page through the direct map).
- `WriteFile` to the console and to a writable file with an unmapped source
  buffer (error 998).
- `VirtualAlloc` with a non-page-aligned explicit base (error 87) and with a
  base overlapping a live mapping (`STATUS_CONFLICTING_ADDRESSES` → 487).

These double as regression tests for T5-02 and T5-13: every `expect_false`
only passes if the NTSTATUS actually reaches user mode and the decoded
length is the requested one.

## Non-goals

- K1 blocking multi-object wake (TASK-06), child-process spawn coverage
  (K3/TASK-06), TLS-callback test image (K4/TASK-04), registry/directory
  syscall conformance through an ntdll import library (K5/TASK-03).
- No new syscalls (explicitly out of scope for this task).
- `map_page` overwrite semantics for loader-created address spaces.

## Verification plan and results

1. `cargo run -p xtask -- lint` — **done, OK** (500-line rule + hygiene +
   no-unwrap guard).
2. `cargo run -p xtask -- test` and `--firmware uefi` — **done, both green**:
   all required markers including `WAIT_MULTI_OK`, `CONFORM_ALL_OK` (with the
   added boundary checks), `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK`; QEMU
   exit code 33.
3. `cargo clippy` for kernel and wincompat crates — **done, clean** (only
   pre-existing warnings).
4. `llvm-readobj` relocation dump for the rebuilt `hello.exe` (sample code
   changed; DLLs untouched) — **done**, see the PR evidence.