# TASK-05 Design Note — Syscall Boundary and User-Memory Safety Audit

- Task: [TASK-05](../in-progress/TASK-05-syscall-boundary-and-user-memory-audit.md)
- Audit: [A-05](../audit/2026-12-21-repository-baseline.md)
- Branch: `task-05-syscall-boundary-audit`
- Status: implemented; verification pending final BIOS/UEFI run
- Findings record: [task05-syscall-boundary-audit.md](../audit/2026-12-21-task05-syscall-boundary-audit.md)

## Problem

A-05 requires proving that every syscall validates user pointers, lengths,
handles and output writes before touching kernel memory or state, with
negative tests for invalid inputs. The read-only review phase of this task
inventoried all 29 dispatch arms (SSN `0x00..0x1C`) and the shared validation
helpers (`syscalls/user.rs`, `win/handles.rs`, `memory/paging.rs`) and found
concrete boundary violations plus several failure-path and resource issues.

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
- `VirtualAlloc` with a non-page-aligned explicit base (error 87).

These double as regression tests for T5-02: every `expect_false` only passes
if the NTSTATUS actually reaches user mode.

## Non-goals

- K1 blocking multi-object wake (TASK-06), child-process spawn coverage
  (K3/TASK-06), TLS-callback test image (K4/TASK-04), registry/directory
  syscall conformance through an ntdll import library (K5/TASK-03).
- No new syscalls (explicitly out of scope for this task).
- `map_page` overwrite semantics for loader-created address spaces.

## Verification plan

1. `cargo run -p xtask -- lint` — 500-line rule + hygiene + no-unwrap guard.
2. `cargo run -p xtask -- test` and `--firmware uefi` — all required markers
   including `CONFORM_ALL_OK` with the added checks, `STDIN_OK`, QEMU exit 33.
3. `cargo clippy` for kernel and wincompat crates.
4. `llvm-readobj` relocation dump for the rebuilt `hello.exe` (sample code
   changed; DLLs untouched).