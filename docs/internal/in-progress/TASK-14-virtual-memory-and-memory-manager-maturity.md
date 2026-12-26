# TASK-14 — Virtual Memory and Memory Manager Maturity

- Priority: P1
- Status: In progress — Phases A-F implemented on branch `task-14-vm-regions`; only the TASK-15-gated VRAM/multi-GPU discovery remains
- Evidence: `docs/public/architecture-overview.md` (Memory management; paging; page-fault behavior)
- Depends on: TASK-05, TASK-10
- Design notes: [Phase A](../processing/task-14-phase-a-vm-regions.md),
  [Phase B](../processing/task-14-phase-b-faults-and-demand-zero.md),
  [Phase C](../processing/task-14-phase-c-allocator-decision.md),
  [Phase D](../processing/task-14-phase-d-accounting.md),
  [Phase E + TLB contract](../processing/task-14-phase-e-tlb-contract.md),
  [Phase F](../processing/task-14-phase-f-stress-and-evidence.md)

## Objective

Move beyond the current fixed-layout, baseline memory implementation toward a robust virtual-memory manager with explicit allocation semantics, fault handling, resource accounting, reclamation, and measurable behavior under memory pressure.

## Current baseline and gap

The documented implementation includes a 4-level x86_64 page-table address space, a bitmap frame allocator covering a configured 64 GiB range, a fixed 32 MiB kernel heap, and basic map/protect/unmap helpers. The architecture document states that page faults are currently fatal and demand paging is absent. These capabilities are a starting point, not a mature virtual-memory subsystem.

As of Phase F, the VMA model, demand-zero fault handling, per-process accounting, W^X and local TLB invalidation are implemented; the remaining gaps are listed in the Phase F note.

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

## Progress

### Phase A (2026-12-23) — VM regions, allocator semantics, guard policy

- `kernel/src/memory/vm/` (mod, manage, search, stack) implements the VMA
  model: sorted non-overlapping areas with reservation identity, state
  (Reserved/Committed), protection and kind; reserve/commit/decommit/release/
  protect/register_fixed/remove_fixed; base-0 search over VMAs plus page
  tables; atomic rollback on every failure.
- `ProcessState.vm: VmList` replaces the old `Vec<Allocation>`. Images, main
  stack, stack guard, TEB/PEB/parameters, trampoline and created-thread
  stacks/guards/TEBs are registered as fixed areas the allocator cannot
  modify.
- `NtAllocateVirtualMemory` supports reserve-only, partial commit and
  reserve+commit; `NtFreeVirtualMemory` supports `MEM_DECOMMIT` (keeps the
  reservation) and `MEM_RELEASE` (removes it).
- Every stack has a reserved 64 KiB guard below it; `StackBounds` classifies
  guard/committed faults and caps growth at the declared maximum. Current
  layouts declare no slack, so the guard is a hard bound until Phase B adds
  demand paging.
- Evidence: `cargo run -p xtask -- lint` → `[lint] checked 145 source files:
  OK`; `cargo check -p shakilla-kernel --target x86_64-unknown-none` → 0
  warnings, 0 errors; `cargo run -p xtask -- test` (BIOS) and `--firmware
  uefi` → QEMU exit code 33 with `MEM_SELFTEST_OK`, `VM_REGION_OK`,
  `MEM_STRESS_OK`, `CONFORM_ALL_OK`, `USER_EXIT_OK`.
- Not yet in this phase: fault classification, demand-zero, allocator/heap
  redesign, accounting snapshots, user `VirtualProtect`, W^X validation and
  TLB shootdown contract (gated on TASK-13 remote shootdown, still deferred).

### Phase B (2026-12-23) — fault classification and demand-zero

- `memory/vm/fault.rs` decodes the #PF error code into `FaultClass`
  (`NotPresent`, `Protection`, `ReservedBit`, `ShadowStack`) and prints a
  structured `[pf]` line for unresolved faults.
- `memory/paging/demand.rs`: `MEM_COMMIT` of private anonymous memory writes
  not-present `PAGE_DEMAND_ZERO` markers carrying the requested protection.
  The #PF handler resolves only user not-present faults whose marker allows
  the access, materializing one zeroed frame; protection violations,
  reserved-bit faults, shadow-stack faults and kernel faults are never
  resolved. `user::check_range` prefaults syscall buffers the same way.
  Unmap/decommit/release clear markers; teardown skips them (no frame owned).
- Evidence: `cargo run -p xtask -- lint` → `[lint] checked 147 source files:
  OK`; kernel check 0 warnings, 0 errors; BIOS and UEFI QEMU runs exit 33 with
  `MEM_SELFTEST_OK`, `VM_REGION_OK`, `DEMAND_ZERO_OK`, `MEM_STRESS_OK`,
  `CONFORM_ALL_OK`, `USER_EXIT_OK`.

### Phase C (2026-12-23) — allocator measurements and decisions

- Boot-time `[bench]` micro-benchmarks (frame alloc/free, exhaustion,
  contiguous reserve/free, heap by size class, heap fragmentation) plus bank
  enumeration from the firmware memory map.
- Decisions recorded in
  [the Phase C note](../processing/task-14-phase-c-allocator-decision.md):
  keep the bitmap frame allocator (zeroing dominates, not the scan); keep the
  fixed 32 MiB heap with a documented capacity policy and revisit trigger;
  add a DMA32 limit (`alloc_frame_below`) for UHCI; enumerate usable RAM banks
  and defer NUMA/SRAT and VRAM accounting to the driver/GPU tasks.
- Evidence: kernel check 0 warnings, lint OK, BIOS/UEFI QEMU exit 33 with all
  markers; `[bench]` lines are informational.

### Phase D (2026-12-23) — memory accounting and snapshots

- `VmStats` now reports `areas`, `reserved_bytes`, `committed_bytes`,
  `resident_bytes` (counted from the page tables), `private_bytes` and
  `fixed_bytes`. `[vm]` snapshots are printed at boot, process exit and reap.
- Pinned and reclaimable memory are explicitly not tracked: DMA buffers are
  single-owner (TASK-15) and no reclaim policy exists (TASK-18). This is
  documented in [the Phase D note](../processing/task-14-phase-d-accounting.md)
  instead of reporting fake zeros.
- Evidence: kernel check 0 warnings, lint OK, BIOS/UEFI QEMU exit 33 with all
  markers.

### Phase E (2026-12-23) — W^X, page-table ownership and TLB contract

- W^X for user mappings: `vm::protection_flags` rejects
  `PAGE_EXECUTE_READWRITE` on allocate and protect; the loader already
  enforced it. Documented deviation from Windows until an exception is
  designed (TASK-25).
- Ownership: `unmap_page` reclaims empty intermediate tables bottom-up
  (demand-zero markers keep their table alive); the TASK-10 baseline gap is
  closed.
- Local invalidation centralized in `AddressSpace::invalidate` (invlpg only
  when the space is current); no PCID, so CR3 loads flush the TLB.
- Multi-core shootdown contract written in
  [the Phase E note](../processing/task-14-phase-e-tlb-contract.md): the
  single-owner mutation invariant keeps local invalidation sufficient, and
  the IPI handshake required from TASK-13 is specified. SMP page-table
  mutation remains disabled.
- Evidence: kernel check 0 warnings, lint OK, BIOS/UEFI QEMU exit 33 with all
  markers.

### Phase F (2026-12-23) — stress, property tests and final evidence

- `memory/selftest/vm_property.rs`: model-based differential test (200
  deterministic rounds of reserve/commit/decommit/release/protect) comparing
  per-page state, area ordering and page-table backing after every operation,
  then releasing everything and restoring the frame baseline.
- Pressure: while the frame allocator is exhausted, reserve succeeds, commit
  fails with `OutOfMemory` leaving no markers/tables, and release restores the
  list.
- Reclamation latency added to the boot `[bench]` output; final numbers and
  evidence are recorded in
  [the Phase F note](../processing/task-14-phase-f-stress-and-evidence.md).
- Evidence: kernel check 0 warnings, lint OK, no clippy warning in touched
  files, BIOS/UEFI QEMU exit 33 with all markers.

## Checklist

- [x] Document VMA, physical-frame, page-table and backing-store invariants.
- [x] Add structured page-fault classification and test not-present versus protection faults.
- [x] Implement demand-zero pages for an explicitly limited set of anonymous mappings.
- [x] Test reserve/commit/decommit/release semantics and invalid or overlapping ranges.
- [x] Test stack guard pages, bounded growth and stack overflow behavior.
- [x] Benchmark physical allocator latency, fragmentation and exhaustion against the current implementation.
- [x] Choose and justify the physical allocator and kernel heap growth strategy.
- [x] Add memory accounting and diagnostic snapshots per process and globally.
- [x] Enumerate physical RAM banks (and NUMA hints if available) from firmware tables (`frame::bank_count` reports distinct usable RAM banks; enumeration documented in Phase C notes).
- [blocked/TASK-15] Add multi-GPU/VRAM discovery through TASK-15's driver framework and keep VRAM accounting separate from system RAM. **Planned, not active backlog** until TASK-15 exposes a stable device/VRAM contract and a QEMU/physical test path; do not account VRAM as system RAM.
- [x] Test map/protect/unmap rollback, W^X, NX, user/supervisor permissions and address-space isolation.
- [x] Test local TLB invalidation on one CPU and document the VM-facing multi-core shootdown handshake with TASK-13; do not enable SMP page-table mutation before TASK-13 passes its shootdown tests.
- [x] Stress allocation failures, memory pressure, repeated process creation/exit and complete resource reclamation.
- [x] Run differential and property-based tests for address range, alignment and page-table operations.
- [x] Record latency, fragmentation, resident-memory and reclamation measurements.
- [x] Run lint, Clippy, BIOS/UEFI and stress QEMU tests; retain commit-linked evidence.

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
