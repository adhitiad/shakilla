# TASK-14 Phase B Design Note — Fault Classification and Demand-Zero

- Task: [TASK-14](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- Predecessor: [Phase A](task-14-phase-a-vm-regions.md)
- Status: implemented on branch `task-14-vm-regions`

## Objective

Classify page faults structurally and serve first-touch faults on committed
anonymous memory with zeroed pages, without ever masking a protection
violation, a reserved-bit fault or a kernel fault.

## Fault classification (`memory/vm/fault.rs`)

`PageFaultError` decodes the architectural #PF error code (present, write,
user, reserved, instruction fetch, protection key, shadow stack) into a
`FaultClass`: `NotPresent`, `Protection`, `ReservedBit` or `ShadowStack`.
Classification is pure and is unit-tested in the boot self-test. Unresolved
faults print one structured `[pf]` serial line with the class, CR2 and all
decoded bits.

## Demand-zero model (`memory/paging/demand.rs`)

`VmList::commit` no longer maps pages eagerly. For each page of a private
anonymous commit it writes a leaf entry that is **not present** but carries:

- the software bit `PAGE_DEMAND_ZERO` (bit 9),
- the requested protection bits (user, writable, NX).

The set of eligible pages is therefore explicit: only pages committed through
the private allocator have a marker. Fixed kernel regions (images, stacks,
TEB/PEB, trampoline) are eagerly mapped and never carry markers.

Resolution happens on first access:

1. The #PF handler checks the error code. Only user faults with the present
   bit clear are candidates.
2. `resolve_demand_zero_current` masks CR2 to the page, walks the private user
   tables (supervisor/huge intermediate entries are refused), and requires
   `PAGE_USER` plus write/execute compatibility with the marker.
3. On success it allocates one zeroed frame, writes the present entry with the
   stored protection, invalidates the TLB entry when the space is current, and
   the faulting instruction is retried.
4. Any mismatch returns to the existing path: VEH for user exceptions, fatal
   dump for kernel exceptions. Kernel faults are never resolved.

`user::check_range` applies the same resolver to syscall buffers: an untouched
committed buffer is prefaulted exactly like a first access, while a
protection mismatch still returns `STATUS_ACCESS_VIOLATION`. This keeps
`VirtualAlloc` + `ReadFile`/`WriteFile` working without eager pages.

Supporting page-table changes: `unmap`/`decommit` clear markers, `protect`
reprograms marker protection without materializing, and `destroy_space` skips
markers (they own no frame).

## Explicit limits

- Only 4 KiB anonymous private memory is demand-zero. File-backed, shared,
  stack-growth and image mappings keep their current eager behaviour.
- Guard regions are reserved with no marker: a guard access is never resolved
  as demand-zero (tested).
- No page reclamation, swap or overcommit policy: a marker resolves only when
  a frame is available; allocation failure falls back to the exception path.

## Tests and evidence

- `memory::selftest::vm`: fault classification truth table; commit creates
  markers without consuming frames; first touch consumes exactly one frame and
  yields zeroed, writable memory; write access to a read-only marker is
  refused while read access resolves; protect transitions on markers and
  present pages; decommit returns frames and clears markers; guard addresses
  never resolve; exact frame-baseline restoration.
- `conformance_mem.c`: `DEMAND_ZERO_OK` marker covering first-touch zero fill,
  round-trip, kernel-side prefault through `WriteFile`, and rejection of a
  write buffer on a read-only committed page (error 998).
- BIOS and UEFI QEMU runs exit 33 with `MEM_SELFTEST_OK`, `VM_REGION_OK`,
  `DEMAND_ZERO_OK`, `MEM_STRESS_OK`, `CONFORM_ALL_OK` and `USER_EXIT_OK`.
