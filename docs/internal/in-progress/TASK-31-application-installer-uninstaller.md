# TASK-31 — Application Installer/Uninstaller

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-06 (process lifecycle), TASK-07 (filesystem), TASK-23 (desktop), TASK-28 (writable filesystem), TASK-30 (package manager)

## Objective

Define and implement Shakilla's application installer and uninstaller — a system for installing PE applications to Shakilla with proper registration, and cleanly removing them with file and registry cleanup. The system must integrate with the PE subsystem and Windows compatibility layer, never claiming Windows Installer parity without executable evidence.

## Scope

- A standalone installer executable (PE format) for installing applications
- An uninstaller that runs with proper permissions and cleanup
- Installation paths: `$SYSTEMROOT\Programs\` for system apps, `%LOCALAPPDATA%\Programs\` for user apps
- Registry integration (limited, read-only initially)
- Start menu shortcut creation during install
- Desktop shortcut creation during install
- Uninstall entry in Start menu with proper metadata
- File association registration (basic types: .txt, .exe)
- No custom actions, no rollback, no MSI support
- Integration with Windows-compatible APIs: CreateProcess, RegSetValue, CreateShortcut
- Error handling with user-friendly messages
- Silent install mode with command-line flags

## Checklist

- [ ] Design the installer/uninstaller workflow
- [ ] Design the installation path structure and environment variables
- [ ] Implement file copy operations with progress feedback
- [ ] Implement registry write operations (limited scope)
- [ ] Implement start menu shortcut creation
- [ ] Implement desktop shortcut creation
- [ ] Implement uninstall entry registration
- [ ] Build the installer/uninstaller as PE executables and verify they load in QEMU
- [ ] Test installation of sample PE applications
- [ ] Run installer tests and verify output markers (INST_OK, UNINST_OK, SHORTCUT_OK)
- [ ] Update API reference with installer API documentation
- [ ] Update architecture overview with installation layer

## Acceptance criteria

The installer and uninstaller run as PE executables, successfully install and uninstall PE applications with proper shortcuts and registry entries, and tests show all markers. No claim of "Windows Installer" is made until working executables demonstrate the features.

## Out of scope

MSI format support, rollback points, custom actions, silent uninstall via uninstall string, repair functionality, per-machine/per-user complexity, group policy integration, and general "installer" claims without working executables.