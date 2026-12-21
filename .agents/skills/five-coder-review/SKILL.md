# Skill: Five Coder Review

Use when reviewing or landing kernel, ABI or Windows-compatibility changes that
must follow the project's low-level safety and verification standards. The
binding merge criteria live in `.agents/rules/08-pr-merge-gate.md`.

## Scope

- Kernel modules under `kernel/` (or future `crates/kernel/`).
- ABI/shared types under `crates/abi/` or `crates/pe/`.
- Windows compatibility code: PE loader, ntdll/kernel32 stubs, syscall
  handlers.

## Review flow

1. **Design note**: open the change as a small, separate PR or branch and write
   a short design note: target API, kernel primitive it maps to, memory and
   ABI impact.
2. **API compatibility mapping**: list every Windows/NT entry point touched and
   map it to the kernel service that implements it. Mark stubs explicitly.
3. **Safety review**: enforce `#![no_std]`, explicit `#[repr(C)]` layouts,
   bounds-checked reads, and a `// SAFETY:` comment on every non-trivial
   `unsafe` block explaining memory invariants, pointer validity and buffer
   bounds.
4. **Binary and relocation check**: build the affected PE images and inspect
   them with `llvm-readobj` / `llvm-objdump` (sections, entry point, import and
   base-relocation directories) before booting.
5. **QEMU verification**: run `cargo run -p xtask -- test` (and
   `--firmware uefi` when relevant). Require the serial markers and QEMU exit
   code 33. Never claim boot or runtime success from compilation alone.

## Hard rules

- No `unwrap()`, `expect()`, silent panics or unreachable recoverable errors in
  kernel/compat paths. Return a central error enum (for example `PeError` or an
  NTSTATUS) with a specific message.
- User-mode pointers are never trusted: validate range, canonicality, mapped
  user page and write permission before any read or write.
- PE parsing is zero-copy where possible: keep borrows into the original image
  bytes and avoid heap copies before user mode starts.
- New kernel dependencies need a one-line justification in
  `docs/public/architecture-overview.md`.
- Documentation sync follows `.agents/rules/06-language-and-docs.md`.

## Required evidence before a PR

Attach or reference all of the following; a change is not review-ready without
them:

1. **Clean compile log**:
   - `cargo check -p shakilla-kernel --target x86_64-unknown-none`
   - `cargo clippy -p shakilla-kernel --target x86_64-unknown-none`
     (warnings triaged, no new `unwrap`/`expect`, no suspicious pointer casts)
   - userland build through `cargo run -p xtask -- build`
2. **Binary and relocation dump** for every touched PE image, using the
   `llvm-readobj` / `llvm-objdump` from `llvm-tools-preview`:
   - `llvm-readobj --file-headers --sections --relocations <image.exe|.dll>`
   - confirm DOS `MZ`, NT `PE\0\0`, section table, import directory and a
     complete base-relocation dump (or an explicit "no relocation table" note
     when the image loads at its preferred base).
3. **QEMU boot proof**: `cargo run -p xtask -- test` (and
   `--firmware uefi` when boot or memory layout changed) showing the serial
   markers and QEMU exit code 33.

## Tools

- `rustup` with `x86_64-unknown-none`, `x86_64-unknown-uefi`,
  `x86_64-pc-windows-msvc` and `llvm-tools-preview`.
- `qemu-system-x86_64` (native or WSL fallback through xtask); use the QEMU
  GDB stub for interactive page-fault debugging.
- `llvm-readobj`, `llvm-objdump`, `llvm-dwarfdump` for binary and debug info
  inspection without a host OS runtime.
- `cargo-bloat` for kernel memory footprint, `cargo-expand` for macro and
  `#[no_mangle]` / `extern "C"` layout checks.
- `heaptrack` (conditional) only when a `wincompat` module actually uses `alloc`
  and dynamic allocations need leak checks.
