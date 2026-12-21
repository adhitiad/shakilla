---
name: kernel-module
description: Add a new kernel source module in Shakilla while keeping files small, safe and documented.
---

# Skill: add a kernel module

## Steps

1. **Decide the layer** under `kernel/src/`:
   - `arch/` — CPU, GDT/IDT/TSS, MSRs, interrupts, syscall entry/exit assembly.
   - `memory/` — frame allocator, kernel heap, per-process address spaces/paging.
   - `loader/` — PE parsing, section mapping, relocations, imports.
   - `win/` — Windows structures and semantics (TEB/PEB, NTSTATUS helpers, etc.).
   - `fs/` — initramfs and future on-disk filesystems.
   - `syscalls/` — NT-style syscall implementations, grouped by area.
   - `process.rs` — process/thread model, loading and entering ring 3.
2. **Keep it small** — target under 300 lines per file; hard limit 500.
   One file = one responsibility. Use a folder + `mod.rs` when a subsystem has several.
3. **no_std hygiene**
   - `use alloc::vec::Vec;` etc.; no `std`.
   - Return `Result`/`Option`; panics only for boot invariants.
   - Mark `unsafe` blocks with `// SAFETY:` comments.
   - Statics shared across cores/interrupts use `spin::Mutex` or atomics; avoid
     holding locks while printing or switching address spaces unless documented.
4. **Wiring** — declare the module in its parent `mod.rs`/`main.rs`. If initialization
   order matters, add it to the boot sequence with a one-line comment explaining why
   it sits there.
5. **Constants** — hardware/Windows constants get names and a short comment with the
   source layout or spec reference.
6. **Build & verify** — `cargo run -p xtask -- lint` then `cargo run -p xtask -- test`.
   Show the serial output in your report.
