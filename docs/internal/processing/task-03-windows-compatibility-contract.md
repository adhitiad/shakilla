# TASK-03 Design Note — Compatibility Contract, Conformance Suite, and the Defects It Exposed

- Date: 2026-12-21
- Branch: `task-03-windows-compatibility-contract`, verified commit
  `9205039` on main `791c71e` (TASK-02 merged via PR #2; this task audits
  the matrix TASK-02 repaired)
- Task: [TASK-03](../in-progress/TASK-03-windows-compatibility-contract.md)
- Audit: A-03, A-12; corrects the root-cause hypothesis of TASK-02 audit V-02

## 1. Goal and non-goals

Goal: define the Windows-compatibility contract precisely (status
vocabulary, per-API constraints, deviations, evidence) and prove every
`Tested` claim with an executable test in the existing QEMU boot contract.

Non-goals (kept out on purpose):

- Implementing new Win32 APIs or expanding the API surface.
- Fixing the wait-lifecycle defects (blocking multi-object wake, timeout
  sign convention, child-process lifecycle) — those are TASK-06. The task
  documents them with exact root causes instead.
- Executing any third-party PE workload — prerequisites are missing and the
  workload register's promotion rules apply.

Kernel/userland changes are limited to defects that **block the contract**:
an API whose documented behavior cannot be observed or whose documented
failure path panics the kernel cannot be marked Tested honestly.

## 2. Defects found by the audit and fixed here

### D-fix-1 — syscall return-value convention (kernel, ABI contract)

`syscalls/mod.rs` dispatched every handler, then wrote the NTSTATUS into
`state.threads[state.current].frame.rax` — the thread's *saved* frame —
instead of the *live* `SyscallFrame` on the kernel syscall stack that the
entry stub pops into the user registers. Every immediate syscall therefore
returned its **SSN** as the user-visible status. All SSNs (`0x00..0x1C`) are
small non-negative numbers, so every `kernel32` `status >= 0` check reported
false success; failure paths were unobservable from user mode, and
`WaitForMultipleObjects` returned `0x13` instead of `WAIT_OBJECT_0` (the
TASK-02 V-02 symptom; proven with a temporary diagnostic build printing
`DIAG_WMO=00000013` while both events were signaled and `SetEvent` returned
TRUE).

Fix: write `frame.rax` in the epilogue and mirror it into the saved frame so
a preemption right after the syscall cannot lose the value
(`schedule()` re-saves the live frame). The documented contract
("RAX = SSN in / NTSTATUS out", `crates/abi` header comment,
architecture-overview register table) is now true. No SSN, structure layout
or wire-format change.

Blast-radius analysis: every existing sample check either reads results from
out-parameters (handles, bases, bytes read) or treats `>= 0` as success; the
fix makes real statuses appear (0 on success, negative on failure) without
changing any success path. `ResumeThread` now returns its documented
previous-suspend-count (0/1) instead of SSN 18. Verified: full marker set +
conformance suite on both firmwares.

### D-fix-2 — `STATUS_TIMEOUT` dead arm in the wait wrappers (kernel32)

`STATUS_TIMEOUT = 0x0000_0102` has **success severity** (error bit clear), so
in `WaitForSingleObject`/`WaitForMultipleObjects` the `x if x >= 0` arm
matched before the dedicated `STATUS_TIMEOUT` arm — every timed-out wait
reported `WAIT_OBJECT_0`. Fix: match `STATUS_TIMEOUT` first in both
wrappers. Result-level behavior now matches Win32; the timeout *value* sign
deviation (positive = absolute tick) stays documented (D2) and owned by
TASK-06.

### D-fix-3 — `NtCreateFile` writable files unreachable (kernel)

`create_file` passed the initramfs-mapped name (prefix already stripped,
lowercased) to `WritableFs::create_or_open`, which expects a **full Windows
path** and strips `C:/SHAKILLA/` again (contract documented at
`uvc_consumer.rs`). Double normalization rejected every create disposition
with `STATUS_OBJECT_NAME_NOT_FOUND`; the writable in-memory filesystem was
reachable only through the internal UVC consumer path. Fix: pass the full
user path. The whole writable-file surface is now covered end-to-end through
Win32 (`conform:writable_*` checks). `STATUS_OBJECT_NAME_COLLISION` moved
from a local constant in `fs/writable.rs` to `crates/abi` (new constant
only; no ABI/layout change) and is documented.

### D-fix-4 — `NtTls` user-triggerable kernel panic (kernel)

`TLS_FREE` indexed `thread.tls[slot]` for every thread without a length
check. Threads created after a slot allocation carry shorter vectors
(`Thread::new` starts empty), so `TlsFree` from ring 3 panicked the kernel
("index out of bounds", found by the conformance suite; QEMU exit 35 with
`KERNEL PANIC`). This violated the safety contract "the kernel must never
crash on user input". Fix: length-guard the loop, and size new threads' TLS
vectors to the current slot count in `create_thread` so set/get/free behave
uniformly on every thread.

### D-fix-5 — `NtQueryDirectoryFile` name truncation (kernel)

Enumeration applied `chars().skip(8)` to `WritableFs::names()` keys, which
are already relative to the `C:\Shakilla\` root — truncating 8 real
characters off every name. Fix: return the keys verbatim. Path remains
unexercised (no Win32 wrapper, K5) but the documented behavior is now true.

### D-fix-6 — `NtCreateThread` rejected a NULL ThreadId (kernel)

Win32 `CreateThread` allows `lpThreadId = NULL` and the `kernel32` wrapper
forwards NULL, but the kernel validated/wrote the pointer unconditionally —
page 0 is never mapped, so the call failed with `STATUS_ACCESS_VIOLATION`.
Fix: skip validation and write-back when the pointer is NULL (same pattern
`NtCreateProcess` already uses for its optional thread-handle output).

### D-fix-7 — stale `GetCommandLineW` comment (kernel32)

The comment claimed `CommandLine.Buffer` at `+0x70`; the code correctly
reads `+0x78` (header at `+0x70`, `.Buffer` at `+0x08` per
`win/environment.rs`). Comment fixed (rule 02: stale comments are bugs).

## 3. Conformance suite design

`userland/samples/conformance.h` + `conformance.c` + `conformance_fs.c`,
linked into `Apps/hello.exe` by xtask and run from its entry point before
the stdin scenario (single boot verifies the whole documented scope; no
initramfs entry change). 117 named checks across 11 areas: environment,
console, virtual memory, initramfs files, writable files, handles, threads,
waits, events, TLS, clock/termination. (106 at the first push; +11 in the
PR review iteration, see §8.)

Contract mechanics:

- Every check asserts documented matrix behavior, **including documented
  deviations** (EOF reads, auto-reset consumption, TlsGetValue on invalid
  slots, collision→317) so regressions are visible and the deviations stay
  pinned until an owning task changes them deliberately.
- Known-defect paths (blocking WMO wake, timeout-0 polling, child spawn)
  are deliberately not asserted; the matrix names them K1–K5 with owners.
- Output: one `CONFORM_ALL_OK` marker on success; one
  `CONFORM_FAIL <name> [err=<got> want=<want>]` line per failed check.
  `xtask` adds `CONFORM_ALL_OK` to `REQUIRED_MARKERS` and `CONFORM_FAIL` to
  `FAILURE_MARKERS`, so any single failed check fails the run.
- Safety of the suite itself: no check can block indefinitely (invalid
  handles are checked before blocking; finite waits resolve to
  `WAIT_TIMEOUT` deterministically under the absolute-tick deviation;
  zero-length console writes avoid serial noise), and no check terminates
  the process.
- Error capture discipline: `GetLastError()` is read immediately after the
  failing call (before any printing can clobber the TEB value).

## 4. Tooling changes

- `xtask/src/qemu/mod.rs`: `REQUIRED_MARKERS` += `WAIT_MULTI_OK`,
  `CONFORM_ALL_OK`; `FAILURE_MARKERS` += `CONFORM_FAIL`
  (`WAIT_MULTI_FAIL` was already listed; the sample now prints it).
- `xtask/src/build.rs`: compile the two conformance sources into `hello.exe`.
- `xtask/src/lint.rs`: scan roots were stale after the crates migration
  (`pe/`, `userland/ntdll`, `userland/kernel32` no longer exist); now
  `kernel`, `crates`, `userland`, `xtask`, with the no-unwrap guard on
  `crates/wincompat/ntdll|kernel32` and the syscall-instruction allowance on
  `crates/wincompat/ntdll/src/lib.rs`. Verified: no new violations (110
  files, exit 0).

## 5. Safety and ABI analysis

- No new `unsafe`, no SSN/structure/constant layout changes; the only ABI
  crate addition is the `STATUS_OBJECT_NAME_COLLISION` constant.
- D-fix-4 removes a user-triggerable panic path; D-fix-6 removes an
  incorrect rejection; both narrow rather than widen kernel behavior.
- D-fix-1 changes what user mode observes in RAX for immediate syscalls:
  real NTSTATUS instead of SSN. All in-tree consumers were analyzed
  (success paths unaffected; failure paths become observable, which is the
  point). External unmodified Windows binaries are not a target either way.
- `hello.exe` grows from `0x5000` to `0x8000` bytes (SizeOfImage), still
  below the loader's 256 MiB cap; relocation table present (1 block),
  preferred base honored.

## 6. Verification plan and results

1. `cargo run -p xtask -- lint` — 110 files OK (exit 0).
2. `cargo clippy -p shakilla-kernel --target x86_64-unknown-none`,
   `-p shakilla-pe -p shakilla-abi`, `-p ntdll -p kernel32 --target
   x86_64-pc-windows-msvc` — all exit 0 (no new warnings from touched code).
3. `cargo run -p xtask -- test` (BIOS) and `--firmware uefi` — all required
   markers incl. `WAIT_MULTI_OK` + `CONFORM_ALL_OK`, no failure markers,
   QEMU exit 33 (WSL QEMU path; logs under `E:\opencode\tmp\task03-final-*`).
4. PE evidence: `llvm-readobj --file-headers --sections --relocations` for
   all four images (`E:\opencode\tmp\task03-evidence\pe-relocations.txt`);
   relocation/TLS facts folded into the public matrix.

## 7. Residual risks

- The conformance suite pins current behavior of documented deviations; if
  TASK-06 fixes D2/D3 (timeout semantics), the pinned assertions
  (`wait_single_timeout`, D4/D4a rows) must be revisited deliberately.
- K1 (blocking multi-object wake) can still end a run silently if some
  future sample blocks in WMO; the suite never does, and the matrix warns.
- VEH/registry/directory paths remain unexercised (K5) until an `ntdll`
  import library or Win32 wrappers exist.

## 8. Post-PR review iteration (second push)

PR #3 automated reviews (Codex inline findings, Kilo suggestions) were
triaged against this task's boundary. Details in the
[audit record](../audit/2026-12-21-task03-compatibility-audit.md) section
"PR review iteration"; summary of the code deltas:

- `kernel/src/syscalls/files.rs`: create dispositions consult the
  initramfs namespace before touching the writable filesystem (no shadowing
  of read-only names: `CREATE_NEW` → `STATUS_OBJECT_NAME_COLLISION`, other
  dispositions → `STATUS_ACCESS_DENIED`); writable handles now set
  `readable: read_access` so a `GENERIC_WRITE`-only handle cannot read.
- `crates/wincompat/kernel32/src/events.rs`: Win32 `BOOL` normalization
  (nonzero = TRUE) for `manual_reset`/`initial_state`; the kernel keeps the
  strict 0/1 validation for direct `NtCreateEvent` callers.
- Suite: `valloc_zero_fill` (zeroed-page assertion before any store),
  `writable_write_only_read_denied`, `create_new_initramfs_shadow*`,
  `create_always_initramfs_denied`, `createevent_nonzero_*` (replaces the
  `createevent_bad_manual_reset` pin); content reopen uses
  `GENERIC_READ | GENERIC_WRITE`. 106 → 117 checks.
- Trailing newlines appended to the three conformance sources (Kilo).

Safety analysis is unchanged in kind: no new `unsafe`, no ABI layout
changes, both kernel deltas narrow behavior (reject shadow creates; enforce
requested access) and are covered by new negative checks. The full
verification chain (lint, clippy, BIOS + UEFI) re-ran on the iteration
tree before the second push.