# TASK-06 — Process, Thread, and Handle Lifecycle

- Priority: P1
- Status: Not started
- Audit: A-06
- Depends on: TASK-05, TASK-10

## Objective
Define correct ownership and cleanup for processes, threads, waitable objects, and handles before broadening the process API.

## Scope
- Remove the hardcoded child executable path from the process-creation contract; design explicit image/path input and validation.
- Specify handle allocation, pseudo-handles, access rights, close behavior, object lifetime, and stale-handle rejection.
- Specify thread/process states and legal transitions.
- Review wait-any/wait-all semantics, timeout units, termination wakeups, and cleanup.
- Define synchronization object ownership and process isolation.

## Checklist
- [ ] Document process and thread state machines.
- [ ] Document handle table ownership and generation/stale-handle strategy.
- [ ] Test invalid, duplicate, closed, and reused handles.
- [ ] Test thread exit, process exit, waiters, and suspended-thread resume.
- [ ] Test wait-any, wait-all, timeout, and object deletion races.
- [ ] Ensure process termination reclaims address space, stacks, TEBs, handles, and object references.
- [ ] Replace hardcoded child image selection with a validated contract (or explicitly defer it).
- [ ] Run lint and BIOS/UEFI QEMU tests.
- [ ] Update compatibility documentation.

## Acceptance criteria
Lifecycle transitions and cleanup are deterministic; no dangling handles, leaked process resources, or permanently blocked waiters occur in the tested cases.

## Out of scope
Full Windows Object Manager, APC delivery, or full NT process semantics.
