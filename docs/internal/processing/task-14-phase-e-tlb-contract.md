# TASK-14 Phase E Note and TLB Shootdown Contract

- Task: [TASK-14](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- Predecessors: [Phase A](task-14-phase-a-vm-regions.md),
  [Phase B](task-14-phase-b-faults-and-demand-zero.md),
  [Phase C](task-14-phase-c-allocator-decision.md),
  [Phase D](task-14-phase-d-accounting.md)
- Related: [TASK-13](../in-progress/TASK-13-preemptive-scheduler-and-smp-foundation.md)
- Status: implemented on branch `task-14-vm-regions`

## Objective

Close the protection and ownership gaps of the VM layer: enforce W^X on user
mappings, reclaim intermediate page tables when the last leaf goes away, and
write down the TLB invalidation contract the scheduler (TASK-13) must satisfy
before any multi-core page-table mutation is enabled.

## W^X

`vm::protection_flags` rejects `PAGE_EXECUTE_READWRITE` (Win32 `0x40`) for every
user mapping, on both the allocate and the protect paths. `PAGE_EXECUTE_READ`,
`PAGE_READWRITE` and the rest of the basic set remain available. The PE loader
already rejected RWX sections and verifies final per-page protections, so the
loader and the allocator now enforce the same rule.

This is a deliberate, documented deviation from Windows (which permits RWX
memory, for example for JIT engines). There is no exception today; adding one
requires a documented opt-in and belongs to the compatibility surface tracked
by TASK-25. `PAGE_EXECUTE_WRITECOPY` remains unsupported.

## Page-table ownership and reclamation

Ownership rules:

1. Every intermediate table below a user PML4 entry is private to exactly one
   address space. Shared kernel entries are supervisor-only and are never
   followed by `walk_user_leaf`.
2. A failed mapping frees every table it created, in reverse order
   (`map_leaf` rollback), and a failed multi-page operation restores the VMA
   list and clears the pages it mapped.
3. `unmap_page` now frees intermediate tables bottom-up once every entry of a
   table is zero. Demand-zero markers count as entries, so a table holding
   them is kept. Reclamation stops at the first non-empty table, and it never
   touches a supervisor intermediate entry.
4. A frame is returned to the allocator only after its translation was
   cleared, and never while a VMA still owns it.

This closes the TASK-10 baseline gap "intermediate tables are freed only on
rollback or teardown". Address churn (`VirtualAlloc`/`VirtualFree`, thread
stacks, decommit) now returns page-table frames instead of leaking them until
process exit, which the per-process accounting and the self-test baseline
checks observe.

## Local TLB invalidation

Every page-table change that can leave a stale local TLB entry invalidates it:

- present-to-absent (`unmap`, `decommit`, `release`) and permission changes
  (`protect`) invalidate the leaf;
- materializing a demand-zero marker invalidates the leaf;
- writing a present leaf invalidates the address as well (re-mapping).

`paging::AddressSpace::invalidate` performs `invlpg` only when the address
space being changed is the one loaded in CR3. Mutating a non-current space (a
child process being set up, a process being torn down) is correct without a
local invalidation because no CPU is executing in it.

There is no PCID support: every CR3 load flushes the whole TLB of that CPU, so
switching address spaces also removes stale entries.

## Why remote shootdown is not enabled yet

The current kernel satisfies a **single-owner mutation invariant**:

- a process runs on at most one CPU at a time (`ProcessState.owner`), and all
  page-table mutation through syscalls happens on that CPU while its address
  space is current;
- address-space teardown (`destroy_space`) runs only after the process
  switched away from every CPU, under the process-table lock;
- no address space is shared between processes (no shared sections), and no
  cross-process `VirtualAllocEx`/`NtProtectVirtualMemory` equivalent exists.

Under that invariant a local `invlpg` is sufficient and no remote CPU can hold
a live translation of a mutated page. TASK-13 implements per-CPU IPI delivery
but explicitly defers remote TLB shootdown, so this invariant must stay in
force. **Multi-core page-table mutation of one address space must not be
enabled before TASK-13 passes shootdown tests.**

## Contract required from TASK-13 before enabling SMP mutation

When an address space can be mutated from a CPU other than its owner (or while
another CPU holds it), every mutation must use this handshake:

1. The mutator writes the page table under the process-table lock (or a
   per-address-space lock).
2. It builds a shootdown request `{ address_space_root, start_va, end_va }`
   and sends an IPI to every CPU whose current CR3 equals `address_space_root`
   (a per-CPU "loaded root" record), plus any CPU that may still hold cached
   translations of that root.
3. Each target CPU, in interrupt context, executes `invlpg` for every page in
   the range (or reloads CR3 when the range is large) and acknowledges.
4. The mutator waits for every acknowledgement **before** returning a frame to
   the allocator or reusing the address range.
5. CPUs that are idle or running another address space acknowledge without
   invalidating.

The requester must never free a frame that a target CPU could still translate.
Until this exists and is tested, the only supported mutation model is the
single-owner one above.

## Verification

- Kernel self-test: RWX rejection, marker protection enforcement, exact frame
  baseline restoration after commit/decommit/release (now including
  intermediate-table reclamation), guard regions never demand-zero resolved.
- User-mode conformance: `VirtualAlloc` with `PAGE_EXECUTE_READWRITE` fails
  with 87, `PAGE_EXECUTE_READ` succeeds, and the existing allocation churn
  reuses addresses after `VirtualFree` - a stale TLB entry would surface as a
  wrong zero-fill or a content mismatch.
- BIOS and UEFI QEMU runs exit 33 with all markers.
