# TASK-05 — Syscall Boundary and User-Memory Safety Audit

- Priority: P1
- Status: Not started
- Audit: A-05
- Depends on: none

## Objective
Prove that every syscall safely validates user pointers, lengths, handles, and output writes before accessing kernel memory or changing kernel state.

## Scope
- Inventory every syscall dispatch case and its argument contract.
- Audit null pointers, canonical/user-range limits, alignment, integer overflow, zero length, cross-page buffers, and permissions.
- Check time-of-check/time-of-use assumptions and active address-space ownership.
- Ensure failures return documented NTSTATUS values and do not partially mutate state.
- Add negative tests using invalid user buffers.

## Checklist
- [ ] Build a syscall-by-syscall argument and pointer inventory.
- [ ] Verify all user reads require readable user mappings.
- [ ] Verify all kernel-to-user writes require writable user mappings.
- [ ] Verify length multiplication/addition uses checked arithmetic.
- [ ] Test unmapped, read-only, noncanonical, overflowing, null, and cross-page pointers.
- [ ] Test invalid handles and invalid structure alignment.
- [ ] Review copy loops and maximum transfer sizes.
- [ ] Verify all failure paths leave locks, references, and state consistent.
- [ ] Run lint and BIOS/UEFI QEMU tests.
- [ ] Record remaining unsupported semantics in the API matrix.

## Acceptance criteria
No syscall can dereference an unchecked user pointer. Negative tests return controlled errors and do not panic or corrupt the kernel.

## Out of scope
Adding new syscalls before the existing boundary is audited.
