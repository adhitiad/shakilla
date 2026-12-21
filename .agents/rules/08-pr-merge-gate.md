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

## Merge criteria

Merge only when all five stages are complete and the PR attaches:

- clean compile and `cargo clippy` logs,
- the QEMU boot log with success markers,
- the complete relocation/binary dump for affected images.

If any stage cannot be completed, the change stays open or is reverted; it is
never merged on the strength of a successful build alone.
