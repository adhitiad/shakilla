# TASK-32 — WinRust & RSCode Integration into Shakilla

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-22 (default apps contract), TASK-23 (windowing/GUI), TASK-26 (shell), TASK-27 (desktop), TASK-28 (writable filesystem), TASK-29 (graphics), TASK-30 (package manager), TASK-31 (installer)

## Objective

Define and implement the integration of WinRust (Rust IDE) and RSCode (TypeScript/JS-based code editor) into the Shakilla OS ecosystem, with proper desktop integration, package management, and verified execution evidence. **RSCode must be installable during OS installation (optional), appear with desktop icon after installation like installed app, and be uninstallable after installation.** Both applications use **Latest** version from their respective repositories, with automatic update capability enabled by default but user can enable/disable through System Preferences.

## Scope

- Package the WinRust (Latest) executable and dependencies into a .shpkg format with update URL and default auto-update enabled
- Package the RSCode (Latest) executable and dependencies into a .shpkg format with update URL and default auto-update enabled
- Create installer packages with desktop shortcuts and start menu entries
- **RSCode desktop icon:** RSCode must appear on desktop after installation (like installed application)
- **RSCode optional install:** User can deselect RSCode during OS installation to prevent installation
- **RSCode uninstallable:** User can uninstall RSCode after installation via package manager
- Implement automatic update mechanism that checks for new versions online and is enabled by default
- **User can enable/disable auto-update** for all default apps through System Preferences (TASK-33)
- Verify both applications run in QEMU with proper GUI integration
- Create integration tests that demonstrate:
  - WinRust can open, edit and save Rust source files
  - RSCode can open, edit and save TypeScript/JavaScript files
  - Both applications persist settings to writable filesystem
  - Both applications check for updates from upstream repositories by default
  - Both applications respect user settings for auto-update disable/enable
  - Both applications can be launched from desktop/taskbar
  - RSCode desktop icon appears after installation
  - RSCode can be uninstalled and desktop icon removed
- Document the integration process and any compatibility notes
- **Important**: Automatic updates are enabled by default; users can disable them in application settings. PC must be online for update functionality.
- No claim of "full IDE support" is made until executable evidence demonstrates core features

## Checklist

- [ ] Analyze WinRust dependencies and create integration plan for Latest version
- [ ] Analyze RSCode dependencies and create integration plan for Latest version
- [ ] Package WinRust (Latest) into Shakilla package format with update URL and default auto-update enabled
- [ ] Package RSCode (Latest) into Shakilla package format with update URL and default auto-update enabled
- [ ] Create WinRust installer with desktop shortcut and auto-update mechanism (default enabled)
- [ ] Create RSCode installer with desktop shortcut and auto-update mechanism (default enabled)
- [ ] Implement RSCode desktop icon creation during OS installation (optional)
- [ ] Implement RSCode uninstall support that removes desktop icon
- [ ] Implement user settings UI to enable/disable automatic updates per app (TASK-33)
- [ ] Test WinRust installation and verify it launches in QEMU
- [ ] Test RSCode installation and verify it launches in QEMU
- [ ] Test RSCode desktop icon appears after installation
- [ ] Test RSCode uninstall removes desktop icon
- [ ] Test WinRust auto-update mechanism enabled by default with internet connection
- [ ] Test WinRust auto-update mechanism disabled via settings
- [ ] Test RSCode auto-update mechanism enabled by default with internet connection
- [ ] Test RSCode auto-update mechanism disabled via settings
- [ ] Verify WinRust can edit/save Rust files in writable filesystem
- [ ] Verify RSCode can edit/save TypeScript/JS files in writable filesystem
- [ ] Run integration test suite with WINRUST_OK and RSCODE_OK markers
- [ ] Update API reference with IDE integration documentation
- [ ] Update workload register with WinRust and RSCode as "Integrated" stage

## Acceptance criteria

Both WinRust and RSCode (Latest versions) install and run in QEMU with verified markers, can edit/save files, integrate with the Shakilla desktop environment, RSCode appears with desktop icon after installation, RSCode can be uninstalled (removing desktop icon), support automatic updates with internet connection enabled by default but user can enable/disable. Applications must provide settings to disable auto-updates. No claim of "IDE integration" is made until working executables demonstrate the features.

## Out of scope

Full plugin ecosystem support, language server protocol integration, debugging capabilities beyond basic features, project auto-discovery, terminal integration within the IDE, automatic offline update deferral, rollback of failed updates when disabled by user, and general "IDE support" claims without working executables.