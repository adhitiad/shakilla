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
  cross-process termination. Verified with `CHILD_SPAWNED` marker.
- Vectored exception handling: `NtAddVectoredExceptionHandler`,
  `NtRemoveVectoredExceptionHandler`, `NtExceptionComplete`; VEH dispatch on
  user-mode exceptions via trampoline page.
- Basic per-thread TLS: `NtTls`, `TlsAlloc`, `TlsFree`, `TlsSetValue`,
  `TlsGetValue`.
- Allocation-free PE/COFF parser crate `shakilla-pe` used by the kernel loader.
- Agent rules, skills and the Five Coder Review / PR merge gate workflow.
- Public/internal documentation split with ADR, subsystem, debugging and
  release-checklist notes.

### Notes

- Shakilla uses its own syscall numbers (`0x00..0x18`); unmodified Windows
  `ntdll.dll` binaries are not a target yet.
- Console input: `NtReadFile` on stdin via COM2 serial input, verified
  end-to-end in QEMU (BIOS + UEFI) with `STDIN_OK` marker; PS/2 keyboard
  implemented but monitor `sendkey` injection not yet observed by guest.
