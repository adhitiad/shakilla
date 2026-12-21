# Task Workflow

Internal task management uses four phases. Every task starts as an idea or
bug report and moves through the phases in order; a task only reaches **Done**
after the PR merge gate in `.agents/rules/08-pr-merge-gate.md` passes.

## 1. Planning

Decide what to work on before writing code.

- Collect ideas, bug reports and feature requests as issues.
- Define scope, priority and an explicit **definition of done** (which markers,
  which binaries, which firmware: BIOS, UEFI or both).
- Link the task to the relevant ADR (`adr/`), subsystem note (`subsystems/`)
  and milestone in [roadmap.md](roadmap.md).

Output: a scoped task entry in `in-progress/` with its design reference.

## 2. Processing

Prepare the technical design.

- Identify which kernel, ABI, loader, scheduler, driver or userland modules
  are affected and check cross-module dependencies.
- Draft the interface: syscall SSNs and NTSTATUS values, Win32 signatures,
  shared structs in `crates/abi`, and which kernel primitive implements the
  call.
- Split the work into small commits and check zero-copy transfer rules.
- Make sure a matching ADR exists or write one under `adr/` when the change
  alters an architecture decision.

Output: a design/RFC document (for example
[processing/crates-migration.md](processing/crates-migration.md)) and a work
branch.

## 3. In Progress

Implement and verify actively.

- Work on a separate branch; track it in [in-progress/README.md](in-progress/README.md).
- Follow `no_std` and memory-safety rules: every non-trivial `unsafe` block
  has a `// SAFETY:` comment, no `unwrap()`/`expect()`, errors through the
  central enum.
- Add or extend the sample test so new behaviour prints a recognizable marker.
- Run `cargo run -p xtask -- lint`, the unit/integration checks and the QEMU
  boot test (`cargo run -p xtask -- test`, plus `--firmware uefi` when boot or
  memory layout changed).
- Collect binary evidence with `llvm-readobj` / `llvm-objdump`.
- Open a Pull Request and iterate on review feedback.

## 4. Done

Finish and document.

- The Pull Request passes CI/CD and is merged to the main branch.
- Public docs, internal docs/ADRs and [CHANGELOG.md](../../CHANGELOG.md) are
  updated if behaviour, APIs or architecture changed.
- The task entry moves to [done/README.md](done/README.md) with the
  verification evidence (clean lint/clippy, QEMU exit code 33 and markers,
  relocation dump where a PE image was touched).
- The issue is closed.

## Directory map

| Phase | Location |
| --- | --- |
| Planning | [roadmap.md](roadmap.md), issue tracker |
| Processing | [processing/](processing/) and [adr/](adr/) |
| In Progress | [in-progress/](in-progress/) |
| Done | [done/](done/) |
