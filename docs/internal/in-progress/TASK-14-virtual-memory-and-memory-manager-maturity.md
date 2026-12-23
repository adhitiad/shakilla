# TASK-14 — Virtual Memory and Memory Manager Maturity

- Priority: P1
- Status: Not started
- Evidence: `docs/public/architecture-overview.md` (Memory management; paging; page-fault behavior)
- Depends on: TASK-05, TASK-10

## Objective

Move beyond the current fixed-layout, baseline memory implementation toward a robust virtual-memory manager with explicit allocation semantics, fault handling, resource accounting, reclamation, and measurable behavior under memory pressure.

## Current baseline and gap

The documented implementation includes a 4-level x86_64 page-table address space, a bitmap frame allocator covering a configured 64 GiB range, a fixed 32 MiB kernel heap, and basic map/protect/unmap helpers. The architecture document states that page faults are currently fatal and demand paging is absent. These capabilities are a starting point, not a mature virtual-memory subsystem.

## Scope

### Virtual address-space model
- Define virtual memory regions (VMAs), ownership, permissions, backing source, lifecycle, and overlap rules.
- Separate reserve, commit, decommit, release, map, unmap, and protect semantics; validate alignment, overflow and address-space limits.
- Introduce guard pages and stack growth policy with explicit maximum sizes and fault validation.
- Centralize per-process address-space metadata and ensure teardown is complete.

### Page-fault and backing model
- Classify page faults (not-present, protection violation, reserved-bit, kernel fault) and produce structured diagnostics.
- Add demand-zero paging for explicitly eligible anonymous regions.
- Design file-backed mapping only after VFS/storage semantics are defined by TASK-07.
- Consider copy-on-write only after fork/process semantics and fault handling have deterministic tests.
- Keep swap/pagefile, compression, huge pages and NUMA policy as separately gated extensions; they are not automatic requirements for calling the initial VM foundation complete.

### Physical memory and allocators
- Reassess the bitmap allocator using fragmentation, allocation latency, memory-size and contiguous-allocation benchmarks.
- Select an allocator design (bitmap, buddy, zones or a justified hybrid) based on measurements and hardware constraints.
- Add memory zones/reservations as required by DMA, low-memory and device constraints.
- Replace the fixed-size heap limitation with explicit sizing/growth or a documented capacity policy; evaluate segregated/pool allocators only with workload evidence.
- Add accounting for committed, resident, mapped, pinned, reserved and reclaimable pages.
- Enumerate physical memory regions and NUMA/locality hints from firmware tables (for example ACPI SRAT) so each distinct RAM bank is discoverable and accounted per node; do not assume a single contiguous physical memory range.
- Support multiple GPUs and VRAM banks if present: detect each discrete/video device through TASK-15's driver framework, report VRAM size per device, and keep VMAs for GPU-backed memory separate from system RAM accounting. VRAM is not usable as general system RAM unless a documented driver contract explicitly allows it.

### TLB and protection correctness
- Enforce W^X for user mappings unless a documented exception exists.
- Define page-table ownership and safe rollback for partial mappings.
- Implement local TLB invalidation and define the VM-facing address-space mutation/shootdown contract with TASK-13. TASK-13 owns per-CPU interrupt delivery and remote TLB shootdown; multi-core address-space mutation must remain disabled until that implementation is verified.
- Prevent freeing frames still mapped, pinned or visible to DMA.
- Define kernel/user isolation and protection invariants, including NX, supervisor permissions and guard regions.

## Checklist

- [ ] Document VMA, physical-frame, page-table and backing-store invariants.
- [ ] Add structured page-fault classification and test not-present versus protection faults.
- [ ] Implement demand-zero pages for an explicitly limited set of anonymous mappings.
- [ ] Test reserve/commit/decommit/release semantics and invalid or overlapping ranges.
- [ ] Test stack guard pages, bounded growth and stack overflow behavior.
- [ ] Benchmark physical allocator latency, fragmentation and exhaustion against the current implementation.
- [ ] Choose and justify the physical allocator and kernel heap growth strategy.
- [ ] Add memory accounting and diagnostic snapshots per process and globally.
- [ ] Enumerate physical RAM banks (and NUMA hints if available) from firmware tables; add multi-GPU/VRAM discovery through TASK-15's framework and keep VRAM accounting separate from system RAM.
- [ ] Test map/protect/unmap rollback, W^X, NX, user/supervisor permissions and address-space isolation.
- [ ] Test local TLB invalidation on one CPU and document the VM-facing multi-core shootdown handshake with TASK-13; do not enable SMP page-table mutation before TASK-13 passes its shootdown tests.
- [ ] Stress allocation failures, memory pressure, repeated process creation/exit and complete resource reclamation.
- [ ] Run differential and property-based tests for address range, alignment and page-table operations.
- [ ] Record latency, fragmentation, resident-memory and reclamation measurements.
- [ ] Run lint, Clippy, BIOS/UEFI and stress QEMU tests; retain commit-linked evidence.

## Acceptance criteria

- Memory-region operations have unambiguous, tested semantics and reject invalid, overflowing or overlapping operations safely.
- Eligible demand-zero faults are handled without masking protection violations or kernel faults.
- Allocator/heap behavior is measured under fragmentation and exhaustion; all owned frames and page tables are reclaimed on teardown.
- W^X, NX and user/kernel isolation invariants hold in automated tests.
- Local TLB invalidation is correct for the supported CPU mode; SMP address-space mutation remains blocked until TASK-13 implements and passes remote shootdown tests.
- Memory accounting provides reproducible evidence of leaks and pressure behavior.

## Out of scope

- Claiming complete Windows Virtual Memory Manager compatibility.
- Swap/pagefile, compression, huge pages, NUMA memory policy, memory deduplication or kernel live patching without separate design and tasks.
- File-backed mappings before TASK-07 defines a backing-store contract.
