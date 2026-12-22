# TASK-30 — Package Manager & Application Lifecycle

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-06 (process lifecycle), TASK-07 (filesystem), TASK-23 (desktop), TASK-26 (shell), TASK-28 (writable filesystem)

## Objective

Define and implement Shakilla's package manager and application lifecycle system — a mechanism for installing, updating, and managing PE applications on Shakilla. The system must integrate with the PE subsystem and Windows compatibility layer, never claiming general Windows Store parity without executable evidence.

## Scope

- A package format for PE applications (.shpkg) with manifest
- Package manager as a shell command and optional GUI tool
- Application installation with dependency resolution (basic)
- Application uninstallation with proper cleanup
- Application updates (version management)
- Basic security verification (hash signatures initially)
- Application metadata: name, version, author, description, icon
- Desktop integration: start menu shortcuts, desktop icons
- Uninstall log tracking for proper cleanup
- No automatic background updates, no app sandboxing, no app store backend
- Integration with Windows-compatible APIs: CreateProcess, DeleteFile, CopyFile
- Path-based application discovery (not registry-based)

## Checklist

- [ ] Design the package format (.shpkg) with manifest structure
- [ ] Design the package manager command model (shell + optional GUI)
- [ ] Implement package installation with manifest parsing
- [ ] Implement dependency tracking (basic, no complex dependency tree)
- [ ] Implement application uninstallation with cleanup
- [ ] Implement application version/update checking
- [ ] Implement basic package signature verification (hash-based)
- [ ] Build the package manager and verify it loads in QEMU
- [ ] Test package installation with sample PE applications
- [ ] Run package manager tests and verify output markers (PKG_INSTALL_OK, PKG_UNINSTALL_OK, PKG_VERIFY_OK)
- [ ] Update API reference with package manager API documentation
- [ ] Update architecture overview with package management layer

## Acceptance criteria

The package manager runs as a PE executable and shell command, successfully installs and uninstalls PE applications, and tests show all markers. No claim of "package manager" is made until working executables demonstrate the features.

## Out of scope

App Store backend, automatic cloud sync, complex dependency resolution, app sandboxing, automatic updates, app preview policies, and general "package manager" claims without working executables.