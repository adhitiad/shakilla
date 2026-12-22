# TASK-22 — Default Apps

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-03 (Windows compatibility contract and workload register)
- Execution gates: TASK-23 (windowing/GUI) — primary; TASK-19 (graphics pipeline), TASK-08 (deterministic input), TASK-07 (filesystem)

## Objective
Define which third-party applications Shakilla declares as its default apps — the small, representative set the OS ships and names for its userland — and register the supplied candidates with exact version and role. No default app may be described as running or shipping until it reaches Executed (or Conformance-tested) in the [application compatibility workload register](../application-compatibility-workloads.md).

## Scope
- Define the default-app contract: what "default" means for Shakilla (an app the OS ships inside its image and declares per role), the per-app roles (shell, code editor, launcher, suite), the manifest format (name, role, source URL, upstream version, target architecture and PE subsystem, required facilities), and where the manifest lives.
- Register the four supplied applications as default-app candidates in the workload register (stage: Candidate):
  - **ArtCraft Launcher** (`storytold/craft-launcher` v0.21.0) — app launcher / installer and updater for the Craft suite (role: launcher).
  - **ArtCraft Crafting Apps** (`getartcraft.com` — 17 open-source Rust apps) — creative/productivity suite (role: suite).
  - **RSCode** (`rokartur/rscode`, latest release v1.151.0.4, VS Code 1.151.0 port) — code editor (role: editor).
  - **WinRust** (`HuhDept/WinRust` v0.8.8) — Windows shell replacement: taskbar, file manager, search, task manager, disk cleanup (role: shell).
- Record the prerequisites each app needs before any execution attempt, and keep execution gated on those foundations.
- Keep every default-app row below Executed until guest-side evidence exists.
- Update the roadmap and the task index to list TASK-22 as the default-apps task.

## Checklist
- [ ] Agree the default-app contract (what "default" means, the per-app roles, the manifest format and where it lives).
- [x] Register the four apps as Candidates in the workload register, with exact version, role and architecture.
- [ ] Statically inspect each candidate (PE subsystem, import inventory, runtime dependencies, required OS facilities) before any execution attempt; record the result in the register.
- [ ] Decide the prerequisite subsystem gates per app (shell → windowing/graphics + input; editor → graphics/input + file I/O; launcher → filesystem + process creation; suite → graphics/input) and link those tasks.
- [x] Add TASK-22 to roadmap.md and in-progress/README.md.
- [ ] Do not mark any candidate Loaded or Executed; keep every row at Candidate until guest-side evidence exists.

## Acceptance criteria
The default-app contract is written and bounded (name, role, source URL, upstream version, architecture, required facilities, manifest location); the four candidate apps are registered with that contract and stay at Candidate stage; and no default app is described as running on Shakilla until it has Executed (or Conformance-tested) evidence in the register.

## External reference
The four apps are Windows desktop products (multiple are Windows-only, installer-based GUI apps). The full landscape — shells, launchers, editors, suites — is not a first-pass compatibility gate; the per-app prerequisites and the register's promotion rules are respected, and no compatibility claim is made here.

## Out of scope
Bundling, downloading or executing the apps; modifying upstream code or its build; claiming the apps run on Shakilla; making any app part of the required CI gate.
