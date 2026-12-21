# TASK-02 — Internal Documentation Integrity

- Priority: P1
- Status: Done — PR #2 merged into `main` (merge commit `4c0f9ed`); evidence recorded in [done/README.md](README.md)
- Audit: A-02, A-12
- Depends on: none

## Objective

Create one navigable source of truth for internal project planning and remove broken documentation references.

## Scope

- Add `docs/internal/README.md` and `docs/internal/roadmap.md`.
- Link audit records, active tasks, architecture, compatibility matrix, decisions, and release guidance.
- Correct stale paths such as references to `pe/` or `userland/abi/` where the current tree uses `crates/pe/` and `crates/abi/`.
- Define task lifecycle: Not started, In progress, Blocked, Done; Done requires evidence.
- Keep the in-progress index accurate.

## Checklist

- [x] Add internal documentation index. — `docs/internal/README.md` exists with navigation, project contract, task lifecycle and evidence policy.
- [x] Add roadmap with Now / Next / Later and explicit non-goals. — `docs/internal/roadmap.md`.
- [x] Repair links in README, AGENTS.md, architecture docs, and agent rules. — Stale `pe/`, `userland/ntdll`, `userland/kernel32`, `userland/abi` and `xtask/src/qemu.rs` references fixed in `README.md`, `AGENTS.md`, `CONTRIBUTING.md`, `docs/public/architecture-overview.md`, `docs/public/api-reference.md`, subsystem notes, `.agents/skills/add-syscall` and `.agents/skills/five-coder-review`.
- [x] Correct repository-layout descriptions to match the current tree. — Layout tables now describe `crates/abi`, `crates/pe`, `crates/wincompat` and the reduced `userland/` (C samples); the initramfs is documented as five entries.
- [x] Add task status and evidence conventions. — Lifecycle and evidence policy in `docs/internal/README.md`; maintenance checklist in `in-progress/README.md`; API status vocabulary extended with "Implemented (untested)" in `docs/public/api-reference.md`.
- [x] Check every internal Markdown link. — 79 Markdown files, 179 relative links, all resolve (link-check run 2026-12-21).
- [x] Confirm no task is marked Done without verification evidence. — Only TASK-01 and TASK-02 are Done; TASK-01's evidence (CI run 50759500108, BIOS + UEFI exit 33) is recorded in `README.md` (done index) and the A-01 resolution, TASK-02's in the sections below and in `README.md`.

## Acceptance criteria

All internal links resolve; contributors can locate the roadmap, audits, active tasks, and verification rules from the repository root.

## Verification evidence (2026-12-21)

- `cargo run -p xtask -- test` (BIOS) and `cargo run -p xtask -- test --firmware uefi` at commit `89512f2` (WSL QEMU path): all 18 `REQUIRED_MARKERS` plus `STDIN_OK` present, QEMU exit code 33; serial captured to `target/serial.log`.
- `cargo run -p xtask -- lint`: 89 source files OK.
- Internal Markdown link check: 79 files, 179 relative links, all resolve.
- Documentation claims contradicted by the runs (dormant TLS callbacks, unverified `WaitForMultipleObjects`, dormant child-process path) are recorded in [`../audit/2026-12-21-task02-documentation-verification.md`](../audit/2026-12-21-task02-documentation-verification.md) and corrected in the docs instead of being left as claims.
- `.gitignore` no longer excludes `docs/internal/` (owner decision, 2026-12-21): ADRs, subsystem notes, the done record, workflow/release/debugging docs and the new audit file are trackable, so the internal index and every cross-reference resolve for a fresh clone. `docs/internal/README.md` now links all of them.
- No kernel, ABI or userland code was changed; the boot tests above re-verify the existing tree.

## Out of scope

Changing kernel behavior or expanding Windows API compatibility.
