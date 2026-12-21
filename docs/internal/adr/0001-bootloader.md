# 1. Use the `bootloader` crate for BIOS/UEFI images

- Status: Accepted
- Date: 2026-12

## Context

Shakilla needs a minimal, auditable boot path for both BIOS and UEFI without
writing a custom bootloader or relying on GRUB/LIMBO configuration at runtime.

## Decision

Use `bootloader` 0.11.17 with `BootloaderConfig`: default framebuffer, dynamic
physical-memory mapping and a 256 KiB kernel stack. `xtask` creates the BIOS
and UEFI disk images from the kernel ELF.

## Consequences

- Boot loading, memory map and physical direct map are provided by a reviewed
  crate instead of hand-rolled multiboot/UEFI code.
- The kernel depends on `bootloader_api` for `BootInfo`; this is the only
  boot-related dependency.
- QEMU images are reproducible through xtask; no external bootloader install
  is required from users.
