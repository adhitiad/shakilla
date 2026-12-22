# TASK-22a — Integrate WinRust Taskbar

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-22 (default apps contract), TASK-23 (windowing/GUI layer), TASK-27 (desktop environment)

## Objective

Integrate WinRust taskbar into Shakilla's desktop environment as the default shell taskbar. **Must be optional during OS installation and uninstallable after installation.** No claim of taskbar integration until executable evidence demonstrates core features.

## Scope

- Integrate WinRust taskbar (https://github.com/HuhDept/WinRust v0.8.8) — Win11-style centered icons taskbar
- Wire taskbar into Shakilla window manager (TASK-23) for window list and focus management
- Integrate system tray with Shakilla notifications (TASK-35)
- Support taskbar customization: position, icon size, auto-hide
- User can deselect taskbar during OS installation (optional install)
- User can uninstall taskbar after installation via package manager
- No claim of full taskbar parity until working executable demonstrates features

## Checklist

- [ ] Analyze WinRust taskbar codebase and identify integration points
- [ ] Design taskbar-to-window-manager communication interface
- [ ] Implement taskbar window list integration with TASK-23 window manager
- [ ] Implement system tray integration with notification center
- [ ] Build WinRust taskbar as optional package for Shakilla
- [ ] Add taskbar opt-out flag to installation-time app selection
- [ ] Add taskbar uninstall support to package manager
- [ ] Test taskbar in QEMU environment with sample windows
- [ ] Test taskbar uninstall and reinstall workflow
- [ ] Run taskbar tests with WINRUST_TASKBAR_OK markers
- [ ] Update API reference with taskbar integration documentation

## Acceptance criteria

WinRust taskbar loads as optional package, displays windows in taskbar list, supports system tray notifications, can be deselected during installation, and can be uninstalled post-install. No claim of "taskbar integration" is made until working executables demonstrate the features.

## Out of scope

Full taskbar customization engine, third-party taskbar plugins, advanced taskbar features (live previews, jump lists, etc.), and general "taskbar" claims without working executables.