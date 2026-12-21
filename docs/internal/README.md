# Internal Documentation

This directory contains engineering plans, audit evidence, active tasks, and project decisions. Public capability claims belong in `../public/` and must be backed by repeatable tests.

## Navigation

- [Roadmap](roadmap.md) — Now / Next / Later priorities and explicit non-goals.
- [Audit records](audit/README.md) — evidence-based repository audits and findings.
- [Active tasks](in-progress/README.md) — task files, checklists, dependencies, and acceptance criteria.
- [Processing notes](processing/) — migration and implementation notes.
- [Public architecture](../public/architecture-overview.md) — current architecture.
- [Windows compatibility matrix](../public/api-reference.md) — tested and unsupported API surface.

## Task lifecycle

- **Not started** — task is defined but no implementation work is active.
- **In progress** — implementation or investigation has started.
- **Blocked** — progress depends on an unresolved prerequisite.
- **Done** — acceptance criteria pass and evidence is recorded. A merged code change or completed document alone is not sufficient.

Keep task checklists current. Do not mark a task Done because a file or symbol exists. Kernel/userland changes must satisfy the verification requirements in `.agents/rules/05-verification.md`.

## Evidence policy

Every audit finding must identify its evidence and confidence. Every compatibility claim marked Tested must point to an executable test and the commit at which it passed. Record failures as failures; do not silently lower test requirements.
