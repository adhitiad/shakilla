# TASK-10 — Memory-Management Invariants and Stress Tests

- Priority: P1
- Status: Not started
- Audit: A-10
- Depends on: TASK-05

## Objective
Validate physical frame allocation, page-table ownership, address-space isolation, and mapping teardown under normal and adversarial workloads.

## Scope
- Define invariants for frame ownership, zeroing, reserved regions, page-table lifetime, and user/kernel mapping permissions.
- Review allocation failure and partial-map rollback.
- Test address-space creation/destruction and repeated process lifecycles.
- Verify no user mapping can expose supervisor pages or bypass NX/write protections.
- Measure memory use and detect leaks under stress.

## Checklist
- [ ] Document allocator and page-table invariants.
- [ ] Test frame allocate/free, double-free rejection, zeroing, and exhaustion.
- [ ] Test contiguous allocation boundaries and fragmentation.
- [ ] Test map/protect/unmap and partial failure rollback.
- [ ] Test user/supervisor, writable/read-only, and NX permissions.
- [ ] Test address-space isolation and teardown.
- [ ] Stress repeated process/thread create-exit cycles.
- [ ] Add leak counters or diagnostic snapshots.
- [ ] Run lint and BIOS/UEFI QEMU tests.

## Acceptance criteria
Memory invariants hold under tests; allocation failures return controlled errors; address-space teardown releases owned resources without freeing shared kernel mappings.

## Out of scope
Demand paging, swap, huge pages, or SMP memory reclamation.
