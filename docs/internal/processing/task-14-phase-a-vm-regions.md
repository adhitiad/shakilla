# TASK-14 Phase A Design Note — VM Regions, Reserve/Commit/Decommit/Release, Guard Policy

- Task: [TASK-14](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- Baseline: TASK-10 invariants ([memory subsystem note](../subsystems/memory.md))
- Status: implementation started on branch `task-14-vm-regions`

## Objective

Replace the per-allocation `Vec<Allocation>` bookkeeping with an explicit
virtual-memory area (VMA) model that owns the semantics of reserve, commit,
decommit, release and protect, and make the address-space allocator consult
that model instead of page-table presence alone. Guard pages and bounded stack
policy are part of the same metadata so the Phase B fault handler can validate
faults against declared regions.

## Why the old model is insufficient

`state.allocations` records only fully committed `VirtualAlloc` regions. A
reservation without pages is invisible, so `find_free_region` (a page-table
walk) would hand the same range out twice. `MEM_DECOMMIT` is not representable,
and nothing prevents a thread stack from being mapped on top of a reserved
range. Fixed kernel-created mappings (images, stacks, TEB/PEB, trampoline) are
not tracked at all.

## Model

`kernel/src/memory/vm/` owns:

- `VmArea { base, size, reservation, state, protect, kind }`
  - `state`: `Reserved` (address range owned, no pages) or `Committed`
    (every page in the area is mapped).
  - `reservation`: base address of the reservation the area belongs to.
    Commit/decommit split one reservation into several areas; release acts on
    the whole reservation.
  - `kind`: `Private` (allocator-owned), `Image`, `Stack`, `Guard`, `Teb`,
    `Environment`, `Trampoline`. Only `Private` areas can be changed through
    the user allocator API.
- `VmList` keeps areas sorted by base and non-overlapping. Adjacent areas with
  identical reservation/state/protect/kind are coalesced.

Semantics (documented in `docs/internal/subsystems/memory.md`):

| Operation | Requirement | Effect |
| --- | --- | --- |
| reserve | range free in the VMA list and in the page tables | insert `Reserved` area |
| commit | range inside one reservation, all `Reserved`, `Private` | map zeroed pages, mark `Committed` |
| decommit | range inside one reservation, `Private` | unmap and free committed pages, keep reservation |
| release | base is the reservation base, size 0 | unmap committed pages and remove every area of the reservation |
| protect | range committed, `Private` | change PTE flags and area protection |
| register | kernel-created fixed mapping | insert committed area (guard: reserved) |

Base-0 search walks the VMA list for a gap and still verifies the page tables,
so a range is only reused when it is free in both views.

## Integration

- `ProcessState.vm: VmList` replaces `allocations`.
- `NtAllocateVirtualMemory`: `MEM_RESERVE`, `MEM_COMMIT` and both together.
- `NtFreeVirtualMemory`: `MEM_DECOMMIT` (non-zero size) and `MEM_RELEASE`.
- Fixed regions registered at creation: images, main stack, stack guard, TEB,
  PEB, parameters, strings, trampoline, per-thread stack + guard + TEB.
- Stack policy: `STACK_GUARD_SIZE` (64 KiB) reserved below every stack; stack
  sizes stay bounded (main 1 MiB, created threads up to 16 MiB). Phase B grows
  stacks only inside the declared bound.

## Tests

- Kernel `memory::selftest::vm`: reserve/commit/decommit/release/protect,
  overlap and overflow rejection, duplicate base-0 allocation prevention,
  fixed-region protection from allocator changes, guard bounds and exact
  frame-baseline restoration.
- Userland `conformance_mem.c`: `VM_REGION_OK` marker covering reserve-only,
  partial commit, double-commit rejection, decommit/recommit zero-fill,
  release rules and unsupported allocation types. `xtask` requires the marker.

## Out of scope for Phase A

Demand-zero faults and fault classification (Phase B), allocator/heap redesign
(Phase C), accounting snapshots (Phase D), W^X validation and TLB shootdown
contract (Phase E), multi-core page-table mutation (gated on TASK-13's
shootdown work, which is still deferred).
