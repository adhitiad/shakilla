# Rule 08 — PR merge gate

## Rule

A change to kernel, ABI or Windows-compatibility code may only be merged after
every stage below passes and its evidence is attached. Compilation alone is
never enough.

## Stages

1. **Branch and design note**: work on a separate branch, define the target
   module (`crates/abi`, `crates/kernel`, `crates/wincompat`, or current
   equivalents), and attach a short design note. Every non-trivial `unsafe`
   block carries a `// SAFETY:` comment describing memory invariants, pointer
   validity and buffer bounds.
2. **API and architecture mapping**: map each target API call to the kernel
   primitive that implements it (for example NT memory allocation to the
   internal page-allocation syscall). Check that user-to-kernel transfers are
   zero-copy or bounded; no excessive duplication.
3. **Guardrail review**: the lead reviewer verifies `#![no_std]` compliance,
   documented `unsafe`, and the absence of unhandled `unwrap()`, `expect()` or
   panics. Errors flow through the central enum (for example `PeError` or an
   NTSTATUS), never a silent panic.
4. **Binary and relocation inspection**: run `llvm-readobj` / `llvm-objdump`
   on every touched PE image. Confirm DOS `MZ`, NT `PE\0\0`, section table,
   import directory, and a valid base-relocation table (Data Directory 6), or
   an explicit "loads at preferred base, no relocation table" note.
5. **QEMU boot verification**: boot the build in `qemu-system-x86_64` before
   the PR. GDT/IDT/paging initialization and compatibility-module loading must
   complete without kernel panic or page fault. `cargo run -p xtask -- test`
   must show the serial markers and QEMU exit code 33.
6. **License, dependency and CLA audit** (see
   [09-license-audit.md](09-license-audit.md) and
   [10-license-retroactivity.md](10-license-retroactivity.md)):
   `cargo deny check` passes on the full recursive dependency graph; no
   copyleft (GPL/AGPL/LGPL) dependency inside core subsystems (`crates/abi`,
   `crates/pe`, kernel core, `crates/wincompat/*`); every new source file
   carries the dual-license clause; third-party copyright notices are present
   and unmodified; every PR author has a verified CLA record; and no commit
   changes the license of published code retroactively. A violation blocks the
   merge and the offending dependency or contributor is reported.

## Merge criteria

Merge only when all six stages are complete and the PR attaches:

- clean compile and `cargo clippy` logs,
- the QEMU boot log with success markers,
- the complete relocation/binary dump for affected images,
- the `cargo deny check` output (licenses/bans/advisories/sources) and the
  CLA verification result for every author.

If any stage cannot be completed, the change stays open or is reverted; it is
never merged on the strength of a successful build alone.
