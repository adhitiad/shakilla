# TASK-06 — Process, Thread, and Handle Lifecycle

- Priority: P1
- Status: In progress (K1/K2/K3 fixed by the K-fix batch; remainder below)
- Audit: A-06
- Depends on: TASK-05, TASK-10

## Progress note (2026-12-22, K-fix batch)

The three wait/lifecycle defects formerly owned by this task were fixed on
branch `fix/k1-k2-k3-wait-lifecycle` (stacked on `task-05-syscall-boundary-audit`):

- **K1** — `wake_handle` evaluates single- and multi-object waiters in two
  passes; blocking `WaitForMultipleObjects` now wakes correctly (`WAIT_OBJECT_0`
  for WaitAll, `WAIT_OBJECT_0 + first index` for WaitAny).
- **K2** — timeout convention follows NT: `kernel32` sends negative relative
  values; the kernel decodes negative = relative, zero = poll, positive =
  absolute PIT ticks, null = infinite.
- **K3** — `NtTerminateProcess(CURRENT_PROCESS)` terminates only the calling
  process; process handles are waitable via `NtWaitForSingleObject`;
  cross-process wakes go through `sched::wake_process`; the dispatcher
  persists `current_idx` to `CURRENT_PROCESS_INDEX`; the last-thread
  `NtExitThread` auto-terminates its process; `NtTerminateProcessEx` has an
  `ntdll` stub; `CreateProcessA` fills `PROCESS_INFORMATION`.

Remaining scope for this task (unchanged objectives, reduced checklist):

- [ ] Cross-process thread handles (deviation D1: the child's thread handle
  value belongs to the child's table).
- [ ] Suspended-child resume (`CREATE_SUSPENDED` children currently deadlock
  the cooperative scheduler until resumed; K3 makes the main thread runnable).
- [ ] Zombie process cleanup (terminated processes stay in the global table
  until the 64-process cap; no resource reclamation yet).
- [ ] Multi-object waits containing process handles (currently rejected with
  `STATUS_NOT_SUPPORTED`; a blocked multi-object waiter can only be woken
  through its own process's handle table).
- [ ] Handle close-during-wait semantics.
- [ ] The rest of the original checklist (state machines, stale-handle
  strategy, address-space/stack/TEB reclamation, image-path contract).

## Objective
Define correct ownership and cleanup for processes, threads, waitable objects, and handles before broadening the process API.

## Scope
- Remove the hardcoded child executable path from the process-creation contract; design explicit image/path input and validation.
- Specify handle allocation, pseudo-handles, access rights, close behavior, object lifetime, and stale-handle rejection.
- Specify thread/process states and legal transitions.
- Review wait-any/wait-all semantics, timeout units, termination wakeups, and cleanup.
- Define synchronization object ownership and process isolation.
- Record the scheduling contract needed for correct lifecycle transitions; advanced timer preemption, run-queue policy, CPU affinity and SMP scheduling are scoped to TASK-13 rather than duplicated here.

## Checklist
- [ ] Document process and thread state machines.
- [ ] Document handle table ownership and generation/stale-handle strategy.
- [ ] Test invalid, duplicate, closed, and reused handles.
- [ ] Test thread exit, process exit, waiters, and suspended-thread resume.
- [ ] Test lifecycle transitions while threads are concurrently runnable, blocked, awakened and terminated; record scheduler assumptions for TASK-13.
- [ ] Test wait-any, wait-all, timeout, and object deletion races.
- [ ] Ensure process termination reclaims address space, stacks, TEBs, handles, and object references.
- [ ] Replace hardcoded child image selection with a validated contract (or explicitly defer it).
- [ ] Run lint and BIOS/UEFI QEMU tests.
- [ ] Update compatibility documentation.

## Acceptance criteria
Lifecycle transitions and cleanup are deterministic; no dangling handles, leaked process resources, or permanently blocked waiters occur in the tested cases.

## Out of scope
Full Windows Object Manager, APC delivery, or full NT process semantics. Scheduler performance optimization, timer-driven preemption and SMP are handled by TASK-13.
