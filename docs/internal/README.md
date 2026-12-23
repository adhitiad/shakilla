# Internal Documentation

This directory contains engineering plans, audit evidence, active tasks, and project decisions. Public capability claims belong in `../public/` and must be backed by repeatable tests.

## Navigation

- [Roadmap](roadmap.md) — Now / Next / Later priorities and explicit non-goals.
- [Task workflow](task-workflow.md) — the four task phases (planning, processing, in progress, done) and where each lives.
- [Active tasks](in-progress/README.md) — task files, checklists, dependencies, and acceptance criteria, including scheduler/SMP, VM maturity, drivers, CPU acceleration, telemetry, storage I/O, graphics, parallel compute and adaptive performance management.
- [Done](done/README.md) — merged and verified work with its evidence.
- [Audit records](audit/README.md) — evidence-based repository audits and findings.
- [ADRs](adr/README.md) — architecture decision records.
- [Subsystem notes](subsystems/README.md) — deep technical notes per subsystem (kernel, memory, scheduler, drivers, filesystem, exceptions).
- [Application compatibility workload register](application-compatibility-workloads.md) — external programs, test stages, blockers, and execution evidence.
- [Processing notes](processing/) — migration and implementation design notes.
- [Debugging guide](debugging-guide.md) — QEMU debugging, GDB stub and binary inspection.
- [Status and evidence](status.md) — subsystem status with its evidence, last verified commit and review cadence.
- [Release checklist](release-checklist.md) — gates before opening or merging a release PR.
- [Reproducibility](reproducibility.md) — deterministic vs non-deterministic build inputs and how release artifacts are identified.
- [Version naming](versioning.md) — the `vMAJOR.MINOR.PATCH[-PRERELEASE]` convention for tags, CHANGELOG, artifacts and crate versions.
- [Public architecture](../public/architecture-overview.md) — current architecture.
- [Windows compatibility matrix](../public/api-reference.md) — tested and unsupported API surface.

## Project contract

Shakilla is the OS being built. Its Windows-compatible user-mode environment is one OS subsystem. External programs are test workloads, not OS components or proof of compatibility by their mere presence.

A third-party application must not be described as running on Shakilla until it reaches the **Executed** evidence level in the workload register. A compatibility claim requires the narrower **Conformance-tested** level and must identify the exact binary, behavior, and environment tested.

## Task lifecycle

- **Not started** — task is defined but no implementation work is active.
- **In progress** — implementation or investigation has started.
- **Blocked** — progress depends on an unresolved prerequisite.
- **Done** — acceptance criteria pass and evidence is recorded. A merged code change or completed document alone is not sufficient.

Keep task checklists current. Do not mark a task Done because a file or symbol exists. Kernel/userland changes must satisfy the verification requirements in `.agents/rules/05-verification.md`.

## Evidence policy

Every audit finding must identify its evidence and confidence. Every compatibility claim marked Tested must point to an executable test and the commit at which it passed. Record failures as failures; do not silently lower test requirements.
