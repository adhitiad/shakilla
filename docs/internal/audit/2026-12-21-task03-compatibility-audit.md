# TASK-03 Compatibility Audit — Row Audit, Conformance Suite, and Confirmed Defects

- Date: 2026-12-21
- Repository: `adhitiad/shakilla`
- Branch: `task-03-windows-compatibility-contract`; verified commit
  `9205039` on main `791c71e` (TASK-02 merged via PR #2 and closed out)
- Nature: per-row audit of `docs/public/api-reference.md` against the
  implementation, plus the defect fixes and executable conformance suite
  the task requires. Design note:
  [task-03-windows-compatibility-contract.md](../processing/task-03-windows-compatibility-contract.md).
- Task: [TASK-03](../in-progress/TASK-03-windows-compatibility-contract.md)

## Method

Every row of the compatibility matrix was re-derived from the code:
kernel syscall handlers (`kernel/src/syscalls/`), scheduler wake paths
(`kernel/src/sched/`), PE loader (`kernel/src/loader/`), `ntdll` stubs
(`crates/wincompat/ntdll`), `kernel32` wrappers and the NTSTATUS translation
(`crates/wincompat/kernel32`), test samples (`userland/samples/`), and the
xtask test contract (`xtask/src/qemu/`, `xtask/src/build.rs`). Claims that
could not be reproduced from code or a test run were corrected; behavior
differences from real Windows were classified as documented deviations (D1–D9)
or known defects with owners (K1–K5) in the public matrix.

## Confirmed defects found and fixed under this task

Each fix was proven by the conformance suite or a targeted diagnostic run;
all rows verified green on BIOS and UEFI afterwards.

### F-01 — syscall epilogue returned the SSN instead of the NTSTATUS (Critical for the contract)

- Evidence: `syscalls/mod.rs` `Outcome::Status` wrote
  `state.threads[state.current].frame.rax` (the thread's saved frame) while
  the entry stub pops the live kernel-stack frame. Diagnostic build printed
  `DIAG_WMO=00000013` (the SSN of `NtWaitForMultipleObjects`) to user mode
  while both events were signaled and `SetEvent` returned TRUE;
  `DIAG_ERR=0`. Every immediate syscall returned its SSN; all SSNs are small
  positive numbers, so `kernel32`'s `status >= 0` checks always reported
  success and no failure path was observable.
- Impact: violated the documented "RAX = SSN in / NTSTATUS out" ABI
  (`crates/abi` header, architecture-overview). Root cause of the TASK-02
  audit V-02 symptom (`WAIT_MULTI_OK` missing) — that audit's hypothesis
  ("defect in the wait path or wrapper argument handling") was wrong; the
  wait path and wrapper arguments were correct for the already-signaled case.
- Fix: epilogue writes `frame.rax` and mirrors it into the saved frame.
- Verification: `WAIT_MULTI_OK` appears in both firmwares; failure-path
  checks (`conform:*`) now observe real error codes.

### F-02 — `STATUS_TIMEOUT` dead arm in the wait wrappers (High)

- Evidence: `STATUS_TIMEOUT = 0x0000_0102` (success severity) matched the
  `x if x >= 0` arm before the dedicated arm in `kernel32` WSO/WMO; first
  suite run printed `CONFORM_FAIL wait_single_timeout`.
- Impact: every timed-out wait reported `WAIT_OBJECT_0` — a synchronization
  primitive lying about its result.
- Fix: match `STATUS_TIMEOUT` first in both wrappers.

### F-03 — `NtCreateFile` could not create writable files (High)

- Evidence: `create_file` passed the initramfs-mapped name (prefix stripped)
  to `WritableFs::create_or_open`, which strips `C:/SHAKILLA/` again
  (contract documented at `uvc_consumer.rs`: "expects the full Windows
  path"); first suite run printed `CONFORM_FAIL writable_create`.
- Impact: the per-process writable in-memory filesystem was unreachable
  through the syscall surface; every create disposition failed with
  `STATUS_OBJECT_NAME_NOT_FOUND`.
- Fix: pass the full user path; `STATUS_OBJECT_NAME_COLLISION` moved to
  `crates/abi`. Writable-file create/write/read/reopen/collision are now
  covered end-to-end (`conform:writable_*`).

### F-04 — `NtTls` user-triggerable kernel panic (Critical for safety)

- Evidence: first suite run ended with `KERNEL PANIC: panicked at
  kernel\src\syscalls\tls.rs:36: index out of bounds: the len is 1 but the
  index is 1` and QEMU exit 35. `TLS_FREE` indexed every thread's TLS
  vector unconditionally; threads created after a slot allocation carry
  shorter vectors (`Thread::new` starts empty).
- Impact: any ring-3 program could panic the kernel with one `TlsFree`
  call, violating "the kernel must never crash on user input".
- Fix: length-guarded loop; new threads are sized to the current slot count
  so TLS set/get/free behave uniformly.

### F-05 — `NtQueryDirectoryFile` truncated names (Medium)

- Evidence: code read — `chars().skip(8)` applied to `names()` keys that are
  already root-relative. Not exercised by any test (no wrapper, K5); fixed
  proactively so the documented behavior is true when coverage lands.

### F-06 — `NtCreateThread` rejected NULL ThreadId (Medium)

- Evidence: code read — Win32 allows `lpThreadId = NULL`, the `kernel32`
  wrapper forwards NULL, the kernel validated the pointer unconditionally
  (page 0 unmapped → `STATUS_ACCESS_VIOLATION`). Fixed with a NULL guard
  matching `NtCreateProcess`; covered by `conform:createthread_null_tid`.

### F-07 — stale `GetCommandLineW` comment (Low)

- Evidence: comment claimed `CommandLine.Buffer` at `+0x70`; the code
  correctly reads `+0x78` (header `+0x70`, `.Buffer` `+0x08` per
  `win/environment.rs`). Comment fixed (rule 02).

### F-08 — stale xtask lint roots (Medium, tooling)

- Evidence: `xtask/src/lint.rs` scanned `["kernel", "pe", "userland",
  "xtask"]` and guarded `userland/ntdll|kernel32` — all pre-migration paths.
  `crates/` (abi, pe, wincompat) was outside the 500-line rule and the
  no-unwrap guard, and the syscall-instruction allowance pointed at a
  nonexistent file. Fixed; 110 files now scan clean.

## Documentation rows corrected by the audit

- `NtWriteFile`: console handles are `0x100`–`0x102` (not just stdout/
  stderr); writable in-memory file handles are writable (append at handle
  offset); initramfs handles return `STATUS_ACCESS_DENIED` (not
  `STATUS_INVALID_HANDLE`).
- `NtReadFile`: also reads writable in-memory file handles; EOF succeeds
  with 0 bytes (deviation D4).
- `NtCreateFile`: writable create dispositions supported (F-03); `OPEN_EXISTING`
  never resolves writable files; write access requires `FILE_SHARE_READ`.
- `NtQueryInformationFile`: classes 4/5 also serve writable files.
- `NtWaitForSingleObject`: waits on event handles too (EVENT_OK proves it),
  not "thread handles only".
- `NtWaitForMultipleObjects`: already-signaled case verified (`WAIT_MULTI_OK`);
  blocking-wake defect recorded as K1 with exact root cause (`wake_handle`
  matches only `WaitObject.handle`, ignores the `handles` array).
- `NtResumeThread`: returns the previous suspend count as the NTSTATUS
  value (deviation D7) — now observable after F-01.
- Image-base fallback window: `0x1_0000_0000..0x3_0000_0000` (1..3 GiB);
  the matrix previously said "1..12 GiB".
- Relocation evidence (llvm-readobj): `ntdll.dll`, `kernel32.dll` and
  `Apps/child.exe` carry **no** base-relocation table (preferred-base-only);
  `Apps/hello.exe` carries a one-block table. The architecture overview's
  "hello.exe ... no relocation table" was wrong in both directions. No
  shipped image carries a TLS directory (K4 stands).
- README marker list synced with `REQUIRED_MARKERS` (now includes
  `WAIT_MULTI_OK`, `CONFORM_ALL_OK`).

## PR review iteration (2026-12-21, after first push)

PR #3 received two automated reviews. All findings were triaged against the
task boundary; four were fixed and one was style-only:

- **R-01 (Codex, `files.rs`) — create dispositions shadowed initramfs
  names.** `CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/`TRUNCATE_EXISTING`
  against a read-only initramfs name silently created a per-process writable
  shadow instead of colliding. Fixed in the kernel: create dispositions
  consult the initramfs namespace first — `CREATE_NEW` →
  `STATUS_OBJECT_NAME_COLLISION`, other dispositions →
  `STATUS_ACCESS_DENIED`. New checks: `create_new_initramfs_shadow*`,
  `create_always_initramfs_denied`. The matrix row is now unambiguous.
- **R-02 (Codex, `conformance.c`) — zero-fill never asserted.** The success
  path wrote the endpoints before reading them back, so the documented
  zeroed pages were unverified. Fixed in the suite: `valloc_zero_fill`
  asserts the initial contents before any store.
- **R-03 (Codex, `conformance_fs.c`) — writable handles ignored requested
  access.** Every writable file was installed with `readable: true`, so a
  `GENERIC_WRITE`-only handle could read. Fixed in the kernel: `readable` /
  `writable` reflect `GENERIC_READ` / `GENERIC_WRITE`; the suite reopens
  content checks with read+write and adds `writable_write_only_read_denied`
  (→ `STATUS_ACCESS_DENIED`, Win32 error 5).
- **R-04 (Codex, `conformance.c`) — strict 0/1 rejected Win32 `BOOL`s.**
  `CreateEventA(0, 2, 0, 0)` failed with 87 where Win32 treats any nonzero
  `BOOL` as TRUE. Fixed in the `kernel32` wrapper (normalize before the
  call; the kernel keeps strict validation for direct Nt callers); the
  `createevent_bad_manual_reset` check was replaced by
  `createevent_nonzero_manual_reset*` / `createevent_nonzero_initial_state*`,
  which assert the Win32 behavior (manual-reset `BOOL`=2 stays signaled;
  initial-state `BOOL`=2 starts signaled).
- **R-05 (Kilo) — missing trailing newlines** in `conformance.{c,h}` and
  `conformance_fs.c`; appended.

Suite size after the iteration: **117 named checks** (was 106). Full
re-verification (lint, clippy, BIOS + UEFI) re-ran on the iteration tree
before the second push; results are recorded in the task file evidence
section.

**Branch-hygiene incident and revert (same day).** The review-iteration
commit `e11b802` was created with `git add -A` in a shared working tree and
swept in incomplete TASK-05 work-in-progress from a concurrent session: the
`Outcome::Frame` enum variant without its dispatch match arm (CI compile
error E0004 on the PR merge ref), the unused `user::read_wstr` helper, and
TASK-05 status markers. With the TASK-05 session paused (owner decision), a
follow-up commit restored `kernel/src/syscalls/{mod,user}.rs`,
`kernel/src/syscalls/exceptions.rs`, `docs/internal/in-progress/README.md`
and the TASK-05 task file to their TASK-03-scoped state; the swept WIP is
preserved in the `e11b802` history plus the patch
`E:\opencode\tmp\task05-wip-uncommitted-2209.patch` for that session to
re-apply on its own branch. The reverted tree re-verified green end to end
before the third push: lint exit 0 (110 files), clippy kernel / pe+abi /
ntdll+kernel32 exit 0, BIOS and UEFI all 20 markers incl. `CONFORM_ALL_OK`
(117 checks), QEMU exit 33 (`E:\opencode\tmp\task03-iter3-*.log`). Lesson
recorded for the workflow: commit with explicit paths in shared working
trees, never `git add -A` while other sessions are active.

## Conformance suite (executable evidence)

`userland/samples/conformance.h` + `conformance.c` + `conformance_fs.c`,
linked into `Apps/hello.exe`: **117 named checks** across 11 areas
(environment, console, virtual memory, initramfs files, writable files,
handles, threads, waits, events, TLS, clock/termination), asserting success
and failure/restriction paths including the documented deviations. Output
contract: `CONFORM_ALL_OK` (required marker) or `CONFORM_FAIL <name>`
(failure marker) per failed check. Design rationale and safety analysis in
the design note.

## Verification evidence (this audit's runs)

Environment: Windows host, WSL Ubuntu QEMU path (no native QEMU), debug
builds, `SHAKILLA_QEMU_TIMEOUT` default.

- `cargo run -p xtask -- lint`: 110 source files OK, exit 0
  (`E:\opencode\tmp\task03-final-lint.log`).
- `cargo clippy -p shakilla-kernel --target x86_64-unknown-none`,
  `-p shakilla-pe -p shakilla-abi`, `-p ntdll -p kernel32 --target
  x86_64-pc-windows-msvc`: all exit 0; no new warnings from touched code
  (`E:\opencode\tmp\task03-clippy-*.log`).
- `cargo run -p xtask -- test` (BIOS) and `--firmware uefi`: all 20
  `REQUIRED_MARKERS` present (incl. `WAIT_MULTI_OK`, `CONFORM_ALL_OK`),
  no failure markers, QEMU exit code 33
  (`E:\opencode\tmp\task03-final-bios.log`, `task03-final-uefi.log`,
  `target/serial.log`).
- PE relocation/binary evidence for all four images:
  `E:\opencode\tmp\task03-evidence\pe-relocations.txt`
  (`llvm-readobj --file-headers --sections --relocations`).
- Intermediate diagnostic runs proving F-01..F-04:
  `E:\opencode\tmp\task03-baseline-bios.log`, `task03-bios-run2.log`
  (`DIAG_*` output, `CONFORM_FAIL writable_create`, `CONFORM_FAIL
  wait_single_timeout`, `KERNEL PANIC ... tls.rs:36`, exit 35).
- Final commit SHA: recorded in the TASK-03 task file evidence section.

## Workload register disposition

- `Apps/hello.exe` (in-repo baseline fixture): now also the carrier of the
  conformance suite; the register entry records the BIOS+UEFI evidence above.
  Authoritative pass state for a pushed commit remains the latest CI run.
- WinRust / Storytold / Craft references: unchanged — reference-only or
  candidate-source per the External Reference Review; no third-party
  workload was inspected, loaded, executed or promoted by this task. No
  external PE workload reached an execution attempt, so the import-inventory
  and SHA-256 recording requirements were not triggered; the register's
  promotion rules and the review's boundaries (no full shell/installer as a
  compatibility gate) are respected.

## Residual risks and handoffs

- K1/K2/K3 (blocking WMO wake, timeout sign/poll semantics, child-process
  lifecycle) → TASK-06, with exact root causes recorded in the matrix.
- K4 (TLS-callback path unverified; needs a test image that carries a TLS
  directory) → TASK-04.
- K5 (registry/directory/VEH unexercised; needs an ntdll import library or
  Win32 wrappers) → follow-up coverage task.
- The suite pins current behavior of deviations D4/D4a/D5/D6/D7; when an
  owning task changes one deliberately, the pinned check must be updated in
  the same change.