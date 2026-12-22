# TASK-22b — Integrate WinRust StartMenu

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-22 (default apps contract), TASK-23 (windowing/GUI layer), TASK-27 (desktop environment)

## Objective

Integrate WinRust start menu into Shakilla's desktop environment as the default start menu. **Must be optional during OS installation and uninstallable after installation.** No claim of start menu integration until executable evidence demonstrates core features.

## Scope

- Integrate WinRust start menu (https://github.com/HuhDept/WinRust v0.8.8) — Live tiles and search
- Wire start menu into Shakilla taskbar (TASK-22a) for app launching
- Integrate app catalog with WinRust/RSCODE/other installed applications
- Support live tiles for dynamic content display
- User can deselect start menu during OS installation (optional install)
- User can uninstall start menu after installation via package manager
- No claim of full start menu parity until working executable demonstrates features

## Checklist

- [ ] Analyze WinRust start menu codebase and identify integration points
- [ ] Design start menu-to-taskbar communication interface
- [ ] Implement start menu app launching integration with taskbar
- [ ] Implement live tiles support for dynamic content
- [ ] Build WinRust start menu as optional package for Shakilla
- [ ] Add start menu opt-out flag to installation-time app selection
- [ ] Add start menu uninstall support to package manager
- [ ] Test start menu in QEMU environment with sample apps
- [ ] Test start menu uninstall and reinstall workflow
- [ ] Run start menu tests with WINRUST_STARTMENU_OK markers
- [ ] Update API reference with start menu integration documentation

## Acceptance criteria

WinRust start menu loads as optional package, launches installed applications, supports live tiles, can be deselected during installation, and can be uninstalled post-install. No claim of "start menu integration" is made until working executables demonstrate the features.

## Out of scope

Full start menu customization engine, third-party tile providers, advanced search features, and general "start menu" claims without working executables.