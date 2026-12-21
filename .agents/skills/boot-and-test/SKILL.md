---
name: boot-and-test
description: Build Shakilla, boot it in QEMU under BIOS or UEFI, and verify kernel/userland changes.
---

# Skill: boot and test

## Prerequisites

- Rust toolchain from `rust-toolchain.toml` (nightly, targets `x86_64-unknown-none`,
  `x86_64-unknown-uefi`, `x86_64-pc-windows-msvc`, component `rust-src`, `llvm-tools`).
- QEMU (`qemu-system-x86_64` on `PATH` or in `C:/Program Files/qemu`, or set `QEMU`).
- MinGW-w64 `gcc` on `PATH` for C sample programs.
- For UEFI: OVMF firmware files shipped next to QEMU (`share/edk2-x86_64-code.fd`).

## Commands

```sh
cargo run -p xtask -- lint            # 500-line rule + hygiene checks
cargo run -p xtask -- build           # userland -> initramfs -> kernel -> bios/uefi images
cargo run -p xtask -- test            # BIOS boot, non-interactive, expects exit code 33
cargo run -p xtask -- test --firmware uefi
cargo run -p xtask -- run             # interactive serial console (Ctrl-A X to quit QEMU)
cargo run -p xtask -- run -- -d int   # extra QEMU args after `--`
```

## Pipeline

1. `xtask` builds `userland/` for `x86_64-pc-windows-msvc`: `ntdll.dll`, `kernel32.dll`
   (Rust `no_std` cdylibs) and compiles sample `.exe`s with MinGW `gcc`.
2. `xtask` packs `target/initramfs.img` (simple `SHAKFS01` archive).
3. `xtask` builds `kernel/` for `x86_64-unknown-none`; the kernel embeds the initramfs
   via `include_bytes!`.
4. `xtask` creates a bootable disk image with the `bootloader` crate.
5. QEMU runs with `-serial stdio -display none -device isa-debug-exit,iobase=0xf4`,
   `-m 256M -smp 1`.

## Exit codes and markers

- Kernel success: writes `0x10` to port `0xF4` -> QEMU process exit code `33`.
- Kernel failure: writes `0x11` -> QEMU exit code `35`.
- Serial log must contain `KERNEL_OK` (kernel reached init), `USER_EXIT_OK` and the
  sample marker (e.g. `HELLO_PE_OK`).
- Panics and exceptions print `KERNEL PANIC`, `USER EXCEPTION` or `KERNEL EXCEPTION`
  with vector/error code/RIP/CR2.

## Debugging

- No serial output at all: check BIOS image / QEMU boot order, try `-d int,cpu_reset`.
- User process faults immediately: inspect `RIP`, `CR2`, `error code`; common causes
  are unmapped image pages, wrong stack alignment (`RSP % 16 == 8` at function entry),
  or bad import resolution.
- Kernel faults on `swapgs`/GS access: verify `KERNEL_GS_BASE`/`GS_BASE` MSRs and that
  `swapgs` runs exactly once per syscall entry and exit.
- Kernel fault on NX: EFER.NXE must be enabled before mapping NX pages.
