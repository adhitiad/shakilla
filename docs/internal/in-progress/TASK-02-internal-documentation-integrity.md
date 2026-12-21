# TASK-02 — Internal Documentation Integrity

- Priority: P1
- Status: Not started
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

- [ ] Add internal documentation index.
- [ ] Add roadmap with Now / Next / Later and explicit non-goals.
- [ ] Repair links in README, AGENTS.md, architecture docs, and agent rules.
- [ ] Correct repository-layout descriptions to match the current tree.
- [ ] Add task status and evidence conventions.
- [ ] Check every internal Markdown link.
- [ ] Confirm no task is marked Done without verification evidence.

## Acceptance criteria

All internal links resolve; contributors can locate the roadmap, audits, active tasks, and verification rules from the repository root.

## Out of scope

Changing kernel behavior or expanding Windows API compatibility.
