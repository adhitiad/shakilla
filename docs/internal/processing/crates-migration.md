# Crates Workspace Migration Plan

This document plans the move from the current layout to the requested
`crates/` workspace. Steps 1-3 (workspace members, `pe/` → `crates/pe/`,
`userland/abi/` → `crates/abi/`) are completed; step 4 is partially done —
the `ntdll` and `kernel32` sources now live under
`crates/wincompat/{ntdll,kernel32}`, while `kernel/src/loader/` and
`kernel/src/syscalls/` remain in the kernel crate; steps 5-6 are planned.

## Target layout

```text
Cargo.toml                  # workspace root: members, profiles, default lints
crates/
  abi/                      # shared Microsoft x64 ABI types and constants
  kernel/                   # standalone no_std x86_64-unknown-none kernel
  wincompat/                # no_std Windows compatibility layer
  pe/                       # allocation-free PE/COFF parser (moved from pe/)
xtask/                      # build, lint, initramfs and QEMU orchestration
```

`crates/wincompat/` absorbs the current `kernel/src/loader/` PE mapping,
`kernel/src/syscalls/` NT handlers and the userland `ntdll`/`kernel32` stub
sources, or keeps them as separate crates if the layering requires it. The
final split is decided during the migration PR.

## Current to target mapping

| Current | Target |
| --- | --- |
| `kernel/` | `crates/kernel/` |
| `pe/` | `crates/pe/` |
| `userland/abi/` | `crates/abi/` |
| `kernel/src/loader/`, `kernel/src/syscalls/`, `userland/ntdll/`, `userland/kernel32/` | `crates/wincompat/` (exact split TBD) |
| `xtask/` | unchanged |

## Migration steps

1. Add `crates/` members to the root workspace without removing the old paths;
   keep both compiling during the transition.
2. Move `pe/` to `crates/pe/` first because it already has no kernel coupling.
   Update `kernel/Cargo.toml` path dependency.
3. Move `userland/abi/` to `crates/abi/` and update kernel + userland paths.
4. Split loader/syscalls/userland DLL sources into `crates/wincompat/`,
   preserving the layering rule that only `ntdll` executes `syscall`.
5. Move `kernel/` to `crates/kernel/` and update `xtask` paths, lint roots and
   docs.
6. Remove the old directories only after BIOS and UEFI tests pass with the new
   layout.

## Dependencies and toolchain

- Keep kernel dependencies minimal. Current: `bootloader_api`,
  `linked_list_allocator`, `spin`, `shakilla-abi`, `shakilla-pe`.
- `bitflags`: adopt for GDT/IDT descriptor and page-flag definitions during the
  migration, replacing hand-rolled bit constants. Add with `default-features =
  false` for `no_std`.
- `zerocopy`: adopt for zero-copy PE/COFF header and section reads in
  `crates/pe/`, replacing manual `from_le_bytes` helpers where it improves
  safety without heap allocation.
- Both are added only with concrete usage in the migration PR; no unused
  dependencies are landed.
- Toolchain: `rustup` targets `x86_64-unknown-none`, `x86_64-unknown-uefi`,
  `x86_64-pc-windows-msvc`, component `llvm-tools-preview`.
- Optional dev tools: `cargo-bloat` (kernel size), `cargo-expand` (macro
  inspection), `gdb`/`lldb` (low-level debugging). These are not runtime
  dependencies.

## Verification gate

Every migration step must keep `.agents/skills/five-coder-review/SKILL.md`
green: design note, API mapping, safety review, `llvm-readobj` binary checks,
and `cargo run -p xtask -- test` for BIOS (and UEFI when boot layout changes)
with serial markers and QEMU exit code 33.
