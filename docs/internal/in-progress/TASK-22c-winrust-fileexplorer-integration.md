# TASK-22c — Integrate WinRust File Explorer

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-22 (default apps contract), TASK-23 (windowing/GUI layer), TASK-27 (desktop environment), TASK-28 (writable filesystem)

## Objective

Integrate WinRust file explorer into Shakilla's desktop environment as the default file manager. **Must be optional during OS installation and uninstallable after installation.** No claim of file explorer integration until executable evidence demonstrates core features.

## Scope

- Integrate WinRust file explorer (https://github.com/HuhDept/WinRust v0.8.8) — Full-featured file manager
- Wire file explorer into Shakilla writable filesystem (TASK-28) for read/write operations
- Integrate file associations with WinRust/RSCODE/other installed applications
- Support standard file operations: copy, move, delete, rename, search
- User can deselect file explorer during OS installation (optional install)
- User can uninstall file explorer after installation via package manager
- No claim of full file explorer parity until working executable demonstrates features

## Checklist

- [ ] Analyze WinRust file explorer codebase and identify integration points
- [ ] Design file explorer-to-filesystem communication interface
- [ ] Implement file explorer read/write integration with TASK-28 writable filesystem
- [ ] Implement file association mapping for installed applications
- [ ] Build WinRust file explorer as optional package for Shakilla
- [ ] Add file explorer opt-out flag to installation-time app selection
- [ ] Add file explorer uninstall support to package manager
- [ ] Test file explorer in QEMU environment with sample files
- [ ] Test file explorer uninstall and reinstall workflow
- [ ] Run file explorer tests with WINRUST_FILEEXPLORER_OK markers
- [ ] Update API reference with file explorer integration documentation

## Acceptance criteria

WinRust file explorer loads as optional package, performs file operations on writable filesystem, associates files with installed apps, can be deselected during installation, and can be uninstalled post-install. No claim of "file explorer integration" is made until working executables demonstrate the features.

## Out of scope

Full file explorer customization engine, third-party file provider plugins, advanced file operations (sync, cloud integration, etc.), and general "file explorer" claims without working executables.