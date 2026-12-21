# Contributing

## Toolchain

Install the pinned nightly toolchain and targets:

```sh
rustup toolchain install nightly
rustup component add rust-src llvm-tools-preview
rustup target add x86_64-unknown-none x86_64-unknown-uefi x86_64-pc-windows-msvc
```

Also install MinGW-w64 `gcc`/`dlltool` and `qemu-system-x86_64`. See
[docs/public/getting-started.md](docs/public/getting-started.md).

## Code conventions

- English code, identifiers, comments, commit messages and docs; conversation
  with maintainers may be in Indonesian.
- 500-line hard limit per hand-written source file; split before exceeding.
- `#![no_std]` for kernel and compatibility code; no `unwrap()`/`expect()` in
  kernel, `crates/pe/` or userland compatibility paths.
- Every non-trivial `unsafe` block carries a `// SAFETY:` comment.
- Errors flow through central enums (`PeError`, NTSTATUS), never silent panics.

## Pull request flow

Follow `.agents/rules/08-pr-merge-gate.md` and the
`five-coder-review` skill:

1. Branch + short design note.
2. API/kernel primitive mapping and zero-copy check.
3. Guardrail review (`no_std`, `unsafe`, no panics).
4. `llvm-readobj` / `llvm-objdump` binary and relocation dump.
5. QEMU boot proof (`cargo run -p xtask -- test`, BIOS and UEFI when layout
   changes) with serial markers and exit code 33.

A PR is merged only with clean compile/clippy logs, the QEMU boot log and the
relocation dump attached. The `CI` workflow runs these gates on every push and
pull request and uploads the serial boot log and PE relocation dump as
artifacts.
