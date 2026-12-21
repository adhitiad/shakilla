# Rule 06 — Language and documentation sync

## Language policy

- Repository content (code, identifiers, comments, docs, commit messages, serial log
  messages) is written in **English**.
- Conversation with the user is in **Indonesian**, unless the user switches.

## Documentation files that must stay in sync

| Change | Update |
| --- | --- |
| Syscall added/changed/removed | `docs/public/architecture-overview.md` (syscall table), `crates/abi` |
| Win32 API added or stubbed | `docs/public/api-reference.md` |
| Milestone completed / planned | `docs/internal/roadmap.md` |
| Task phase / RFC / deep design | `docs/internal/` (see its README and `task-workflow.md`) |
| New kernel subsystem or dependency | `docs/public/architecture-overview.md` and `docs/internal/subsystems/` |
| Debug or release procedure change | `docs/internal/debugging-guide.md`, `docs/internal/release-checklist.md` |
| Build/run workflow change | `AGENTS.md`, `README.md` |

## Docs style

- Short paragraphs, tables for inventories (syscalls, APIs, milestones).
- State the current status plainly: working / stub / planned.
- Keep each rule and skill file focused on one topic.
- The root `README.md` is for humans getting started; `AGENTS.md` is the entry point
  for agents; `.agents/rules/` holds the enforceable rules; `.agents/skills/` holds
  step-by-step procedures.
