# Getting Started

## Prerequisites

- Rust nightly as pinned by `rust-toolchain.toml`, with targets
  `x86_64-unknown-none`, `x86_64-unknown-uefi`, `x86_64-pc-windows-msvc` and
  component `rust-src`, `llvm-tools-preview`.
- MinGW-w64 `gcc` and `dlltool` on `PATH`.
- `qemu-system-x86_64`. On Windows, native QEMU is used if found (`QEMU` env
  var or `PATH`); otherwise xtask falls back to WSL with QEMU installed inside
  the chosen distribution.
- For UEFI runs: OVMF firmware (`SHAKILLA_OVMF_CODE` / `SHAKILLA_OVMF_VARS` or
  the default install path; under WSL `/usr/share/OVMF/OVMF_CODE_4M.fd` and
  `OVMF_VARS_4M.fd`).

## Build and run

```sh
cargo run -p xtask -- lint           # 500-line rule + hygiene + no-unwrap guard
cargo run -p xtask -- build          # userland -> initramfs -> kernel -> images
cargo run -p xtask -- test           # BIOS boot test, expects QEMU exit code 33
cargo run -p xtask -- test --firmware uefi
cargo run -p xtask -- run            # interactive serial console (BIOS)
```

A successful `test` prints the serial markers (`KERNEL_OK` ... `USER_EXIT_OK`)
and `[xtask] QEMU exit code: 33`.

## Where to go next

- [architecture-overview.md](architecture-overview.md) — kernel, memory and
  subsystem overview.
- [api-reference.md](api-reference.md) — implemented Win32/NT API matrix.
- Repository `README.md` — command reference and environment variables.
