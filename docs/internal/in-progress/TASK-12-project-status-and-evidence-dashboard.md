# TASK-12 — Project Status and Evidence Dashboard

- Priority: P2
- Status: Not started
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
- [ ] Agree status vocabulary and evidence format.
- [ ] Inventory boot, memory, scheduler, syscall, PE, filesystem, input, USB, and userland.
- [ ] Link every Tested status to a test, CI job, or reproducible command.
- [ ] Mark currently failing or unverified subsystems accurately.
- [ ] Synchronize README, architecture overview, API reference, and roadmap.
- [ ] Record workload binary identity, upstream revision, target, environment, scenario, and evidence for each execution claim.
- [ ] Add last-reviewed date and commit SHA to the status page.
- [ ] Define when the next audit is required.

## External reference
See [External Reference Review](../audit/2026-12-21-external-reference-review.md). Craft Anything's evidence-led workflow is an optional process reference for recording confidence, coverage, and limitations. It does not replace Shakilla's own executable tests, CI results, serial logs, or commit-linked evidence.

## Acceptance criteria
A contributor can determine what is implemented, tested, partial, unsupported, or failing without relying on undocumented assumptions. The application workload register does not describe an application as executed or compatible without guest-side evidence.

## Out of scope
Implementing subsystem features as part of the reporting task.
