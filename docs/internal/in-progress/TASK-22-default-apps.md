# TASK-22 — Default Apps & WinRust Integration

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-03 (Windows compatibility contract and workload register)
- Execution gates: TASK-23 (windowing/GUI) — primary; TASK-19 (graphics pipeline), TASK-08 (deterministic input), TASK-07 (filesystem)

## Objective

Define which third-party applications Shakilla declares as its default apps — the small, representative set the OS ships and names for its userland — and register the supplied candidates with exact version and role. **All default apps must be optional during OS installation (user can deselect) and uninstallable after installation.** All default apps must support auto-update that can be enabled or disabled by user. No default app may be described as running or shipping until it reaches Executed (or Conformance-tested) in the [application compatibility workload register](../application-compatibility-workloads.md).

## Scope

### A. Default-App Contract

- Define the default-app contract: what "default" means for Shakilla (an app the OS ships inside its image and declares per role), the per-app roles (shell, code editor, launcher, suite), the manifest format (name, role, source URL, upstream version, target architecture and PE subsystem, required facilities, installable/uninstallable flag, auto-update enabled/disabled flag), and where the manifest lives.
- Define installation-time opt-out: user can deselect any default app during Shakilla OS installation.
- Define post-install uninstall: any default app can be uninstalled by the user after installation.
- Define auto-update enable/disable per app through System Preferences (TASK-33).

### B. Register Default-App Candidates

Register the following applications as default-app candidates in the workload register (stage: Candidate):

| App | Source URL | Version | Role | Optional Install | Uninstallable | Desktop Icon | Auto-Update |
|-----|-----------|---------|------|------------------|---------------|--------------|-------------|
| **ArtCraft Launcher** | https://github.com/storytold/craft-launcher | Latest | Launcher | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **ArtCraft Crafting Suite** | https://getartcraft.com | Latest | Suite | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **Word Craft** | https://craft.wiki/apps/wordcraft/overview/ | Latest | Word processor | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **Grid Craft** (Excel) | https://craft.wiki/apps/gridcraft/overview/ | Latest | Spreadsheet | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **PDF Craft** | https://craft.wiki/apps/pdfcraft/overview/ | Latest | PDF viewer/editor | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **Deck Craft** (PowerPoint) | https://craft.wiki/apps/deckcraft/overview/ | Latest | Presentation | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **RSCode** | https://github.com/rokartur/rscode | Latest | Code editor | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |
| **WinRust** | https://github.com/HuhDept/WinRust | Latest | Shell + Notepad/TXT editor | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |

**Version Policy:** All apps use **Latest** version from their respective repositories. Auto-update is enabled by default but user can disable through System Preferences.

**Desktop Icon Requirement:** All default apps that are selected during OS installation MUST appear with an icon on the desktop after installation (like installed applications). User can deselect any app during installation to prevent desktop icon creation.

### C. WinRust Integration Sub-Tasks

WinRust (https://github.com/HuhDept/WinRust Latest) is a Windows shell replacement that provides:
- **Taskbar** — Win11-style centered icons taskbar
- **Start Menu** — Live tiles and search
- **File Explorer** — Full-featured file manager
- **Task Manager** — Process management
- **Disk Cleanup** — System maintenance
- **Notepad/TXT editor** — Plain text (.txt) file creation, viewing, and editing (Notepad equivalent)

Sub-tasks for WinRust integration:
- **TASK-22a: Integrate WinRust Taskbar** — Wire WinRust taskbar into Shakilla desktop environment
- **TASK-22b: Integrate WinRust StartMenu** — Wire WinRust start menu into Shakilla desktop environment
- **TASK-22c: Integrate WinRust File Explorer** — Wire WinRust file explorer into Shakilla desktop environment
- **TASK-22g: Integrate WinRust Notepad/TXT editor** — Wire WinRust Notepad/TXT editor as the default .txt file handler

### D. Security Features Sub-Tasks

- **TASK-22d: Design BitLocker Implementation** — Full-disk encryption for Shakilla (no Windows Defender dependency)
- **TASK-22e: Design App Sandbox Architecture** — MSIX/AppContainer equivalent for Shakilla
- **TASK-22f: Design HVCI Implementation** — Virtualization-based code integrity for Shakilla

### E. General Requirements

- Record the prerequisites each app needs before any execution attempt, and keep execution gated on those foundations.
- Keep every default-app row below Executed until guest-side evidence exists.
- Update the roadmap and the task index to list TASK-22 as the default-apps task.

## Checklist

- [ ] Agree the default-app contract (what "default" means, the per-app roles, the manifest format and where it lives).
- [ ] Define installation-time opt-out mechanism (user can deselect apps during OS installation).
- [ ] Define post-install uninstall mechanism for all default apps.
- [ ] Define auto-update enable/disable per app through System Preferences (TASK-33).
- [ ] Register all apps as Candidates in the workload register with Latest version, role and architecture.
- [ ] Define desktop icon creation mechanism for all default apps during OS installation.
- [ ] Define desktop icon removal mechanism when app is uninstalled.
- [ ] Statically inspect each candidate (PE subsystem, import inventory, runtime dependencies, required OS facilities) before any execution attempt; record the result in the register.
- [ ] Decide the prerequisite subsystem gates per app (shell → windowing/graphics + input; editor → graphics/input + file I/O; launcher → filesystem + process creation; suite → graphics/input) and link those tasks.
- [ ] Create sub-task TASK-22a: Integrate WinRust Taskbar.
- [ ] Create sub-task TASK-22b: Integrate WinRust StartMenu.
- [ ] Create sub-task TASK-22c: Integrate WinRust File Explorer.
- [ ] Create sub-task TASK-22d: Design BitLocker Implementation.
- [ ] Create sub-task TASK-22e: Design App Sandbox Architecture.
- [ ] Create sub-task TASK-22f: Design HVCI Implementation.
- [ ] Create sub-task TASK-22g: Integrate WinRust Notepad/TXT editor.
- [x] Add TASK-22 to roadmap.md and in-progress/README.md.
- [ ] Do not mark any candidate Loaded or Executed; keep every row at Candidate until guest-side evidence exists.

## Acceptance criteria

The default-app contract is written and bounded (name, role, source URL, upstream version = Latest, architecture, required facilities, manifest location, optional-install flag, auto-update flag); all candidate apps are registered with Latest version and that contract and stay at Candidate stage; installation-time opt-out, post-install uninstall, desktop icon creation, and auto-update enable/disable are defined; no default app is described as running on Shakilla until it has Executed (or Conformance-tested) evidence in the register.

## External reference

- **WinRust** (https://github.com/HuhDept/WinRust Latest): Windows shell replacement — taskbar, file manager, search, task manager, disk cleanup, Notepad/TXT editor (role: shell + notepad/txt).
- **ArtCraft Launcher** (https://github.com/storytold/craft-launcher Latest): App launcher/installer/updater for Craft suite.
- **ArtCraft Crafting Apps** (https://getartcraft.com Latest): 17 open-source Rust apps — creative/productivity suite.
- **Word Craft** (https://craft.wiki/apps/wordcraft/overview/ Latest): Word processor application.
- **Grid Craft** (https://craft.wiki/apps/gridcraft/overview/ Latest): Spreadsheet application (Excel alternative).
- **PDF Craft** (https://craft.wiki/apps/pdfcraft/overview/ Latest): PDF viewer/editor application.
- **Deck Craft** (https://craft.wiki/apps/deckcraft/overview/ Latest): Presentation application (PowerPoint alternative).
- **RSCode** (https://github.com/rokartur/rscode Latest, VS Code port): Code editor (role: editor).

## Out of scope

Bundling, downloading or executing the apps; modifying upstream code or its build; claiming the apps run on Shakilla; making any app part of the required CI gate; forcing any app as mandatory (all default apps must be optional and uninstallable).