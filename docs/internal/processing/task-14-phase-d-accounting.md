# TASK-14 Phase D Design Note — Memory Accounting and Diagnostic Snapshots

- Task: [TASK-14](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- Predecessors: [Phase A](task-14-phase-a-vm-regions.md),
  [Phase B](task-14-phase-b-faults-and-demand-zero.md),
  [Phase C](task-14-phase-c-allocator-decision.md)
- Status: implemented on branch `task-14-vm-regions`

## Objective

Make memory ownership observable per process and globally so leaks and
memory-pressure behavior can be reproduced from the serial log instead of
inferred.

## Per-process accounting (`VmStats`)

`VmList::stats(&AddressSpace)` walks the VMA list and, for committed areas,
the page tables:

| Field | Meaning |
| --- | --- |
| `areas` | Number of VMA segments |
| `reserved_bytes` | Owned but uncommitted address range (reservations, stack guards) |
| `committed_bytes` | Address range committed (private demand-zero + fixed kernel regions) |
| `resident_bytes` | Committed pages that currently have a backing frame |
| `private_bytes` | Committed bytes owned by the user allocator (`Private`) |
| `fixed_bytes` | Committed bytes owned by kernel-created fixed regions |

`unbacked = committed - resident` is the untapped demand-zero memory. It is
printed but not stored, so it can never disagree with its inputs.

`pinned` and `reclaimable` are **not tracked** and the snapshot says so by
omission:

- Pinned: DMA buffers are allocated and owned exclusively by one driver
  (UHCI), with no shared pinning and no pin registry in the fixed bitmap
  allocator. A real pin count belongs to the driver framework and DMA-zone
  ownership model (TASK-15).
- Reclaimable: nothing can be reclaimed yet - no swap, no page cache and no
  working-set policy. TASK-18 (storage I/O / page cache) owns the first
  reclaimable memory.

## Snapshot format and locations

One `[vm]` line per process:

```
[vm] <tag> pid=<pid> areas=<n> reserved=<bytes> committed=<bytes>
     resident=<bytes> unbacked=<bytes> private=<bytes> fixed=<bytes>
```

- `boot`: initial process after the loader/environment registered its regions.
- `exit`: the process terminating through `terminate_current_process`.
- `reap`: an exited non-current process just before its address space is
  destroyed (its page tables are still walkable, so resident is exact).

Global `[mem]` lines keep reporting frame and heap capacity at `boot`,
`after_selftest` and `exit`.

## Measured evidence (BIOS, 256 MiB QEMU)

| Snapshot | areas | reserved | committed | resident | private | fixed |
| --- | --- | --- | --- | --- | --- | --- |
| boot pid=1 | 10 | 64 KiB | 1.12 MiB | 1.12 MiB | 0 | 1.12 MiB |
| child exit | 12 | 128 KiB | 3.08 MiB | 3.08 MiB | 0 | 3.08 MiB |
| parent exit | 151 | 3 MiB | 29.56 MiB | 29.56 MiB | 0 | 29.56 MiB |

The parent's 151 areas are the never-reclaimed thread stacks/guards/TEBs of
the stress workload (a documented baseline limit, reclaimed only at process
teardown) plus the boot regions; every allocator-created region was released
by the conformance workload, hence `private=0` at exit. `unbacked=0` at exit
is expected: every committed page was touched.

## Limits

- Resident counting is O(committed pages) and runs only at snapshot points.
- Address-space teardown is still the only wholesale reclamation; thread
  stacks/TEBs stay accounted until the process exits.
- No user-queryable accounting syscall yet; TASK-17 (telemetry) owns the
  user-facing surface.
