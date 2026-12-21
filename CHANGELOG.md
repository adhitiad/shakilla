# Changelog

All notable changes to this project are documented here. The format follows
Keep a Changelog and the project follows semantic versioning once releases
start.

## [Unreleased]

### Added

- TASK-03 Windows-compatibility conformance suite:
  `userland/samples/conformance.h`, `conformance.c` and `conformance_fs.c`
  are linked into `Apps/hello.exe` and assert the documented success and
  failure paths of every `Tested` row in `docs/public/api-reference.md` in
  one boot. New serial markers: `CONFORM_ALL_OK` (required) and
  `CONFORM_FAIL <name>` (failure marker). `WAIT_MULTI_OK` is now required
  too.
- Status vocabulary and evidence requirements in
  `docs/public/api-reference.md`: `Tested` / `Partial` / `Implemented` /
  `Stub` / `Unsupported` / `Planned`, replacing the old `Working` label;
  every Tested row cites its serial marker or conformance check name.
- Documented deviation registry (D1–D9) and known-defect registry (K1–K5)
  in the compatibility matrix, each with its owning task.
- Milestone 0: boots in QEMU (BIOS + UEFI) and runs a real PE32+ `hello.exe`
  through `kernel32.dll` → `ntdll.dll` → kernel syscalls.
- Cooperative/syscall-bound scheduler with user threads, `CreateThread`,
  `ExitThread`, `WaitForSingleObject`, `SwitchToThread` and blocking `Sleep`.
- Read-only initramfs filesystem: `NtCreateFile`, `NtReadFile`,
  `NtQueryInformationFile`, `CreateFileA`, `ReadFile`, `GetFileSizeEx`,
  `CloseHandle`.
- Synchronization events: `NtCreateEvent`, `NtSetEvent`, `NtResetEvent`,
  `CreateEventA/W`, `SetEvent`, `ResetEvent`.
- Thread lifecycle: `ResumeThread` and `WaitForMultipleObjects`, including
  `CREATE_SUSPENDED` thread creation and multi-handle waits.
- Process creation: `NtCreateProcess` and `kernel32!CreateProcessA`; multiple
  processes with separate address spaces; `NtTerminateProcessEx` for
  cross-process termination. Implemented but not yet covered by the automated
  test suite (no sample spawns `Apps/child.exe`); see
  `docs/internal/audit/2026-12-21-task02-documentation-verification.md`.
- Vectored exception handling: `NtAddVectoredExceptionHandler`,
  `NtRemoveVectoredExceptionHandler`, `NtExceptionComplete`; VEH dispatch on
  user-mode exceptions via trampoline page.
- Basic per-thread TLS: `NtTls`, `TlsAlloc`, `TlsFree`, `TlsSetValue`,
  `TlsGetValue`.
- Allocation-free PE/COFF parser crate `shakilla-pe` used by the kernel loader.
- Agent rules, skills and the Five Coder Review / PR merge gate workflow.
- Public/internal documentation split with ADR, subsystem, debugging and
  release-checklist notes.

### Changed

- TASK-03 compatibility contract: `docs/public/api-reference.md` re-audited
  row-by-row against the implementation (syscall handlers, `ntdll` stubs,
  `kernel32` wrappers, PE loader, test samples); stale rows corrected
  (console handles include `0x100`; `NtWriteFile`/`NtReadFile`/
  `NtCreateFile`/`NtQueryInformationFile` cover writable in-memory files;
  `NtWaitForSingleObject` waits on events too; the fallback image-base window
  is 1..3 GiB). `xtask lint` now scans `crates/` and guards
  `crates/wincompat` (the roots still pointed at the pre-migration `pe/` and
  `userland/ntdll` paths). Findings recorded in
  `docs/internal/audit/2026-12-21-task03-compatibility-audit.md`.
- TASK-02 documentation integrity: layout tables, syscall tables, marker
  lists, paths and verification statuses synced with the current tree
  (`crates/abi`, `crates/pe`, `crates/wincompat`, `xtask/src/qemu/`); APIs
  without automated coverage are now marked "implemented (untested)" instead
  of "Working". Findings recorded in
  `docs/internal/audit/2026-12-21-task02-documentation-verification.md`.

### Fixed

- TASK-03 syscall return-value contract: the dispatch epilogue wrote the
  NTSTATUS into the thread's *saved* frame instead of the live syscall
  frame, so every immediate syscall returned its SSN as the user-visible
  "status" (e.g. `WaitForMultipleObjects` returned `0x13`). Because all SSNs
  are small positive numbers, `kernel32`'s `status >= 0` checks reported
  false success and no failure path was observable. The epilogue now writes
  `frame.rax` (mirrored into the saved frame), restoring the documented
  "RAX = SSN in / NTSTATUS out" contract. This is also the true root cause
  of the missing `WAIT_MULTI_OK` marker recorded as TASK-02 audit V-02.
- TASK-03 `kernel32` wait wrappers: `STATUS_TIMEOUT` (success severity,
  `0x102`) was matched after the `>= 0` arm in `WaitForSingleObject` and
  `WaitForMultipleObjects`, so every timed-out wait reported
  `WAIT_OBJECT_0`. The timeout arm now matches first.
- TASK-03 `NtCreateFile` writable files: the syscall passed the
  initramfs-mapped name (prefix already stripped) to
  `WritableFs::create_or_open`, which expects a full Windows path and
  strips the prefix again — every create disposition failed with
  `STATUS_OBJECT_NAME_NOT_FOUND`. It now passes the full path; the
  writable in-memory filesystem is exercised end-to-end through Win32.
- TASK-03 `NtTls` kernel panic: `TLS_FREE` indexed every thread's TLS
  vector unconditionally; threads created after a slot allocation carry
  shorter vectors, so `TlsFree` from user mode panicked the kernel
  ("index out of bounds"). The loop is now length-guarded and new threads
  are sized to the current slot count so TLS set/get work on them.
- TASK-03 `NtQueryDirectoryFile`: enumeration truncated each name by 8
  characters (`names()` keys are already relative to the `C:\Shakilla\`
  root). Names are returned verbatim now.
- TASK-03 `NtCreateThread`: a NULL `ThreadId` pointer (allowed by Win32 and
  forwarded by the `kernel32` wrapper) was rejected with
  `STATUS_ACCESS_VIOLATION` because page 0 is never mapped; NULL is now
  accepted as "no output requested".
- TASK-03 `kernel32!GetCommandLineW`: stale comment claimed the
  `CommandLine.Buffer` offset `0x70`; the code correctly reads `+0x78`
  (UNICODE_STRING header at `+0x70`, `.Buffer` at `+0x08`).
- TASK-03 PR review iteration (after the first push): `NtCreateFile` create
  dispositions no longer shadow read-only initramfs names (`CREATE_NEW`
  collides, other dispositions are denied); writable handles now enforce the
  requested access (`readable`/`writable` reflect `GENERIC_READ`/
  `GENERIC_WRITE`); `kernel32!CreateEventA/W` normalize Win32 `BOOL`
  arguments (nonzero = TRUE) while the kernel keeps strict 0/1 validation;
  the conformance suite grew from 106 to 117 checks (zeroed-page assertion,
  write-only read denial, initramfs shadow checks, BOOL normalization
  checks) and the three conformance sources gained trailing newlines.
- CI boot tests: the native QEMU path never created the COM2 UART, so the
  guest's stdin poll read a floating bus (`0xFF`) and every BIOS/UEFI job
  failed with `STDIN_FAIL`. The native path now attaches the COM2 chardev
  socket exactly like the WSL path and injects the test byte through it;
  failures keep `target/serial.log` and `target/qemu-stderr.log` artifacts
  and append the QEMU stderr tail to the error message.

### Notes

- Shakilla uses its own syscall numbers (`0x00..0x1C`); unmodified Windows
  `ntdll.dll` binaries are not a target yet.
- Console input: `NtReadFile` on stdin via COM2 serial input, covered
  end-to-end in QEMU (BIOS + UEFI) by the automated test with the `STDIN_OK`
  marker; the PS/2 keyboard path is implemented but not used by the test
  contract.
