# Rule 01 — File size limit: 500 lines

## Rule

No hand-written source file may be longer than **500 physical lines**.

This applies to Rust, C, assembly, linker scripts, build scripts, `xtask`, userland
DLLs and sample programs. When a file would exceed 500 lines, it **must** be split
into smaller modules.

## How to stay under the limit

- Design modules by responsibility before writing: one job per file.
  - Example kernel modules: `arch/gdt.rs`, `arch/idt.rs`, `memory/frame.rs`,
    `memory/paging.rs`, `loader/pe.rs`, `loader/imports.rs`, `syscalls/io.rs`.
- Start splitting when a file passes roughly **450 lines**; do not wait for 500.
- Split along real seams (data structures vs. logic, parser vs. loader, per-syscall
  groups), never by cutting code at an arbitrary line.
- A split keeps the public interface stable: move items into a submodule and
  re-export (`pub use`) from the original module when callers should not care.
- Prefer `module/mod.rs` + sibling files (`module/part.rs`) over one giant file.

## What is exempt

- Generated or vendored artifacts under `target/`, `Cargo.lock`, binary assets.
- Documentation in Markdown (keep it readable anyway).
- Files owned by third-party dependencies.

## Enforcement

- `cargo run -p xtask -- lint` scans the repository and fails if any hand-written
  source file exceeds 500 lines.
- Code review (human or agent) must reject any change that pushes a file over 500.

## Split checklist

1. Identify the cohesive pieces and their dependencies.
2. Create new files, move code with `pub(crate)`/`pub` visibility as needed.
3. Re-export public items from the original module path.
4. Run `cargo run -p xtask -- test` and `cargo run -p xtask -- lint`.
5. Update docs if module paths are referenced there.
