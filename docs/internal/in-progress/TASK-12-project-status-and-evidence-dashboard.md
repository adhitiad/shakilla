# TASK-12 — Project Status and Evidence Dashboard

- Priority: P2
- Status: In progress — status dashboard implemented; awaiting PR merge
- Audit: A-12
- Depends on: TASK-02, TASK-03

## Objective
Make project status auditable across README, architecture docs, API matrix, roadmap, task index, application workload register, and CI evidence.

## Scope
- Define status terms: Implemented, Tested, Partial, Stub, Unsupported, Planned, Failing.
- Record last verified commit and test evidence for each major subsystem.
- Distinguish source-code presence from initialized, exercised, and verified functionality.
- Add a concise subsystem status table to the internal roadmap or a dedicated status page.
- Keep the application workload register synchronized with actual test evidence.
- Add a review cadence to prevent stale claims.

## Checklist
- [x] Agree status vocabulary and evidence format.
- [x] Inventory boot, memory, scheduler, syscall, PE, filesystem, input, USB, and userland.
- [x] Link every Tested status to a test, CI job, or reproducible command.
- [x] Mark currently failing or unverified subsystems accurately.
- [x] Synchronize README, architecture overview, API reference, and roadmap.
- [x] Record workload binary identity, upstream revision, target, environment, scenario, and evidence for each execution claim.
- [x] Add last-reviewed date and commit SHA to the status page.
- [x] Define when the next audit is required.

## Evidence

- Dashboard: `docs/internal/status.md` (last reviewed 2026-12-23 at
  `b7d226d`; next review at the next release tag or 2027-03-23).
- Vocabulary reuses the API matrix terms and adds `Failing`; it maps to the
  workload register stages without upgrading them.
- Latest green evidence used: CI run
  [51271255337](https://github.com/adhitiad/shakilla/actions/runs/51271255337)
  at `b7d226d` and release run
  [51267504611](https://github.com/adhitiad/shakilla/actions/runs/51267504611)
  at tag `v0.0.1-alpha`.
- Counted facts: 30 required serial markers (`xtask/src/qemu/mod.rs`), 106
  distinct named conformance checks (`userland/samples/conformance*.c`), API
  matrix 50 Tested / 5 Partial / 8 Implemented rows, 22 `shakilla-pe` parser
  tests (`cargo test -p shakilla-pe`: 5 + 17 passed).
- Synchronized: `README.md`, `docs/public/architecture-overview.md`,
  `docs/public/api-reference.md`, `docs/internal/roadmap.md`,
  `docs/internal/README.md`.
- Workload register: the `Apps/hello.exe` row now cites the verified commit and
  CI run, and a filled evidence record (binary identity 42,129 bytes / SHA-256
  `08712683...`, environment from the release `MANIFEST.txt`, scenario,
  negative cases, repeatability, classification) follows the table.
- Limitation: staleness is a documented human rule, not an automated check; the
  release tag run is the recurring verification point.

## External reference
See [External Reference Review](../audit/2026-12-21-external-reference-review.md). Craft Anything's evidence-led workflow is an optional process reference for recording confidence, coverage, and limitations. It does not replace Shakilla's own executable tests, CI results, serial logs, or commit-linked evidence.

## Acceptance criteria
A contributor can determine what is implemented, tested, partial, unsupported, or failing without relying on undocumented assumptions. The application workload register does not describe an application as executed or compatible without guest-side evidence.

## Out of scope
Implementing subsystem features as part of the reporting task.
