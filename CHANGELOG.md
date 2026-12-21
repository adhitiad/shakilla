# Changelog

All notable changes to this project are documented here. The format follows
Keep a Changelog and the project follows semantic versioning once releases
start.

## [Unreleased]

### Added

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

- TASK-02 documentation integrity: layout tables, syscall tables, marker
  lists, paths and verification statuses synced with the current tree
  (`crates/abi`, `crates/pe`, `crates/wincompat`, `xtask/src/qemu/`); APIs
  without automated coverage are now marked "implemented (untested)" instead
  of "Working". Findings recorded in
  `docs/internal/audit/2026-12-21-task02-documentation-verification.md`.

### Fixed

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
