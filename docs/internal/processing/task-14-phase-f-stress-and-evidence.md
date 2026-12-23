# TASK-14 Phase F Note — Stress, Property Tests and Final Evidence

- Task: [TASK-14](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- Predecessors: [Phase A](task-14-phase-a-vm-regions.md),
  [Phase B](task-14-phase-b-faults-and-demand-zero.md),
  [Phase C](task-14-phase-c-allocator-decision.md),
  [Phase D](task-14-phase-d-accounting.md),
  [Phase E](task-14-phase-e-tlb-contract.md)
- Status: implemented on branch `task-14-vm-regions`

## Differential/property test (`memory/selftest/vm_property.rs`)

A deterministic xorshift sequence (fixed seed, 200 rounds) drives
reserve/commit/decommit/release/protect on both the real `VmList` (with real
page tables) and a per-page reference model that tracks `free`/`reserved`/
`committed` plus reservation identity.

After every operation:

- the model and the VMA list must agree on success/failure;
- every page's state must match, the area list must stay sorted, non-zero and
  non-overlapping;
- a committed page must have page-table backing (present leaf or demand-zero
  marker) and a reserved/free page must have none.

At the end every reservation is released through the real API and the exact
frame baseline must be restored (tables reclaimed, no leaked leaves).

## Memory-pressure stress

Inside the existing exhaustion phase (`free_frames == 0`), the VM layer must
still:

- reserve address space (no frames required),
- fail a commit with `OutOfMemory` without leaving markers or intermediate
  tables,
- release the reservation and leave the list empty.

Combined with the pre-existing frame-exhaustion rollback checks, the user-mode
`MEM_STRESS` churn (VirtualAlloc/VirtualFree, thread cycles, child process
cycles) and the process lifecycle suite, this covers allocation failure,
memory pressure, repeated process creation/exit and complete resource
reclamation (address spaces, tables, leaves and VMA metadata).

## Final measurements (BIOS, QEMU 256 MiB, TCG)

Cycle counts are relative within one run; TCG timing is noisy (see the
[Phase C note](task-14-phase-c-allocator-decision.md) for methodology).

| Metric | Value |
| --- | --- |
| Frame alloc / free | ~328,000 / ~7,700 cycles per frame |
| Frame exhaustion alloc | ~12,500 cycles per frame (53,701 frames) |
| Contiguous reserve / free (1,024 frames) | ~4.55 M / ~3.50 M cycles |
| Reclamation of 4 MiB (1,024 pages, 512 resident) | ~330 M cycles (~322,000 per page) |
| Heap alloc 16 B / 64 B / 256 B / 1 KiB / 4 KiB | ~16.3k / 12.0k / 12.0k / 12.4k / 12.7k cycles |
| Heap fragmentation | 256/256 large blocks fit |
| Parent process at exit | 151 areas, 3 MiB reserved, 29.56 MiB committed/resident |
| Global at exit | frames free=46,086 used=15,827; heap used 8,550,624 B |

Reclamation is dominated by per-page table walks and frame frees under TCG;
it is not a hot path (it runs on decommit/release/teardown).

## Final evidence

- `cargo check -p shakilla-kernel --target x86_64-unknown-none`: 0 warnings,
  0 errors.
- `cargo run -p xtask -- lint`: `[lint] checked 149 source files: OK`.
- `cargo clippy -p shakilla-kernel --target x86_64-unknown-none`: no warning
  in any file touched by TASK-14 (the repository still carries pre-existing
  clippy warnings elsewhere; CI does not deny them yet, see status.md).
- `cargo run -p xtask -- test` (BIOS): QEMU exit 33, all required markers
  (`MEM_SELFTEST_OK`, `VM_REGION_OK`, `DEMAND_ZERO_OK`, `MEM_STRESS_OK`,
  `CONFORM_ALL_OK`, `USER_EXIT_OK`, ...).
- `cargo run -p xtask -- test --firmware uefi`: QEMU exit 33, all markers.

## Remaining TASK-14 item

The checklist item that also asks for multi-GPU/VRAM discovery through
TASK-15's framework is only partially complete: physical RAM banks are
enumerated from firmware (Phase C), but VRAM accounting needs the driver
framework (TASK-15) and the GPU pipeline (TASK-19). It is tracked there and
TASK-14 stays open until that part lands.
