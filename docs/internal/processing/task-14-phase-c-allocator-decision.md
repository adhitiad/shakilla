# TASK-14 Phase C Decision Note — Frame Allocator, Zones and Kernel Heap

- Task: [TASK-14](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- Predecessors: [Phase A](task-14-phase-a-vm-regions.md),
  [Phase B](task-14-phase-b-faults-and-demand-zero.md)
- Status: implemented on branch `task-14-vm-regions`

## Objective

Measure the current physical allocator and kernel heap, then either change
them or record an explicit, justified decision and capacity policy. The
measurements are boot-time `[bench]` lines produced by
`kernel/src/memory/selftest/bench.rs` plus the exhaustion timing in
`selftest/mod.rs`.

## Methodology and limits

- QEMU 256 MiB, single CPU, TCG. Cycle counts come from `rdtsc` and are
  **relative within one run**, not absolute hardware numbers. TCG timing is
  noisy: the same operation measured in the sequential exhaustion loop is
  about 20x cheaper than in the scattered 256-frame probe, which a real CPU
  would not show. Decisions below therefore rest on orders of magnitude and
  on structural arguments, not on individual counts.
- BIOS run at the Phase C commit; numbers are rounded.

| Metric | Measured (QEMU TCG) |
| --- | --- |
| Frame alloc (zeroing + bitmap scan) | ~320,000 cycles/frame (first 256 frames) |
| Frame exhaustion alloc (sequential, low free memory) | ~15,000 cycles/frame (53,711 frames) |
| Frame free (bitmap update only) | ~6,700 cycles/frame |
| Contiguous reserve of 1,024 frames | ~4.2 M cycles (~4,200 cycles/frame) |
| Contiguous free of 1,024 frames | ~3.6 M cycles |
| Kernel heap alloc 16 B / 64 B / 256 B / 1 KiB / 4 KiB | ~18.3k / 11.5k / 11.7k / 13.9k / 13.4k cycles/block |
| Heap fragmentation (512 x 64 B, release every other) | 256/256 x 128 B blocks still fit |
| Usable RAM banks (BIOS) | 2 banks: 3,840 + 58,083 frames |

## Decision 1 — Keep the bitmap frame allocator

Evidence:

- Allocation cost is dominated by the mandatory 4 KiB zeroing and direct-map
  write, not by the bitmap word scan: free (scan + bitmap update only) is two
  orders of magnitude cheaper than alloc.
- The scan window is bounded by the highest usable frame. At the 64 GiB
  ceiling the bitmap is 16M frames / 64 = 262,144 words; the round-robin scan
  is a linear array read, and even a full worst-case pass is small compared
  with the zeroing cost measured above.
- Contiguous allocation is a linear per-frame scan but runs once at boot for
  the kernel heap (measured ~4.2 M cycles for 1,024 frames); it is not a hot
  path. Order lists or buddy metadata would only optimize that boot step.
- Buddy/zone allocators would add order metadata, splitting/merging logic and
  a second source of ownership bugs, while the measured bottleneck (zeroing)
  would stay unchanged.

Metadata cost: 4 MiB of BSS for the allocation and usable bitmaps at the
64 GiB ceiling (two bits per frame). That is 1.6% of the current 256 MiB
target and 0.006% at the ceiling; it is fixed and does not scale with workload.

Revisit trigger: physical memory above 64 GiB (bitmap window), removal of the
mandatory zeroing (for example a page cache handing back initialized frames),
or contiguous allocation becoming a runtime hot path (for example large DMA
buffers per request).

## Decision 2 — Zones: low-memory reservation plus a DMA32 limit

- Frames below 1 MiB stay reserved for BIOS structures, the VGA area and the
  real-mode SMP trampoline (already enforced by `LOW_MEMORY_RESERVED`).
- UHCI performs 32-bit bus-mastering DMA, so every UHCI DMA frame now comes
  from `frame::alloc_frame_below(0x1_0000_0000)` (DMA32 zone) instead of the
  unrestricted allocator. On the 256 MiB target the limit never binds, but on
  a machine with memory above 4 GiB the unrestricted allocator could hand the
  controller an unreachable frame. All UHCI allocations (frame list, QH/qTD,
  interrupt and isochronous descriptors, data buffers) use the same helper.
- No other zone is required today: ATA is polled PIO (no bus-master DMA), and
  the remaining device buffers are static kernel memory. A general DMA zone
  registry belongs to TASK-15 when bus-mastering storage/network drivers land.
- VRAM is not system RAM and is not accounted here; it belongs to the GPU
  drivers (TASK-15/TASK-19).

## Decision 3 — Physical RAM banks are enumerated, not assumed contiguous

`frame::init` walks the firmware memory map, reports every distinct usable
bank (`[mem] usable bank N: start..end (frames)`) and records the bank count in
`FrameStats.usable_banks`. The QEMU BIOS target reports two banks, so the
allocator demonstrably handles non-contiguous RAM. NUMA locality hints (ACPI
SRAT) are deferred: the current target is a single node and the kernel has no
per-node policy to feed them into; they belong with the future zone/NUMA work.

## Decision 4 — Keep a fixed 32 MiB kernel heap with a documented capacity policy

Evidence:

- The full boot, conformance and stress workload peaks at ~8.5 MiB heap used
  (exit snapshot), about 25% of the 32 MiB region.
- Heap allocation cost is roughly size-insensitive (~12-18k cycles/block),
  which is the first-fit free-list walk, not a size-class problem. The small
  fragmentation probe still satisfied every larger request, so there is no
  workload evidence for a segregated/pool allocator yet.
- The heap is a physically contiguous region in the direct map, initialized
  once at boot. Every process shares the kernel's direct-map view implicitly;
  growing the heap after processes exist would require mapping new pages into
  every live PML4 (a cross-address-space mapping protocol), which is a larger
  design change than a capacity policy.

Policy:

- `HEAP_PAGES = 8192` (32 MiB) is the documented capacity; per-process caps
  (64 processes, 16,384 handles, 256 TLS slots, 256 MiB per allocation) bound
  how much one process can consume.
- Global allocation failure remains fatal and is documented; callers that can
  return errors do so before reaching the global allocator.
- Revisit trigger: sustained heap use above ~16 MiB (half the region) measured
  by TASK-17 telemetry or a new workload, at which point growth or a
  segregated allocator is designed with that workload's evidence.

## Verification

- `cargo check -p shakilla-kernel --target x86_64-unknown-none`: 0 warnings,
  0 errors.
- `cargo run -p xtask -- lint`: OK.
- BIOS and UEFI QEMU runs exit 33 with all required markers; `[bench]` lines
  are informational and not part of the marker contract.
