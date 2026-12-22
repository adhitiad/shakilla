# TASK-06 — Process, Thread, and Handle Lifecycle

- Priority: P1
- Status: Implemented and verified; awaiting PR review and merge
- Audit: A-06
- Depends on: TASK-05, TASK-10

## Progress note (2026-12-22, TASK-06 implementation)

TASK-06 is implemented on branch `task-06-lifecycle` on top of the K-fix batch:
the K-fix batch had already fixed K1 (two-pass multi-object wake), K2 (NT
timeout convention) and K3 (child-process lifecycle); this task completed the
remaining lifecycle scope.

Implemented:

- **Stable process identity and generation-tagged handles.** Processes are
  identified by PID in `Handle::Process(pid)` / `Handle::Thread { pid, tid }`
  and in `WaitTarget`; handles carry a 16-bit slot generation in the high bits
  (`(gen << 16) | (0x200 + index)`). `ht::remove` advances the generation, slot
  reuse returns a different value, and stale/duplicate/closed handles are
  rejected by every lookup (`kernel/src/win/handles.rs`).
- **System-wide wait evaluation and wakeup.** Wait targets are resolved at
  block time (`Process(pid)`, `Thread{pid, tid}`, `Event{pid, handle}`) with
  the generation-tagged handle stored for close-during-wait. `sched::wake::{evaluate,
  wake_waiters, target_state, consume_auto_reset}` evaluates every blocked
  thread in every process twice (immutable evaluation, then mutation), covering
  single- and multi-object waits, mixed event/thread/process sets and
  parent-owned cross-process child handles (`kernel/src/sched/wake.rs`,
  `kernel/src/syscalls/waits.rs`). `NtWaitForMultipleObjects` now accepts
  process handles.
- **Process creation contract.** `NtCreateProcess` validates a NUL-terminated
  UTF-16 image path (max 260 units, ASCII, optional `\??\`/`\\?\` and drive
  prefixes, `SHAKILLA/` root, `.exe` suffix, no empty/`.`/`..` components or
  extra colons; NULL selects `Apps/child.exe`), normalizes case to the
  initramfs name and requires an existing entry (`kernel/src/syscalls/image.rs`).
  The child's main thread starts Ready or Suspended; both the process handle and
  the parent-owned thread handle `(child_pid, 1)` are installed in the caller's
  table, making suspended-child resume, polling, waiting and termination
  possible from the parent. Every failure after the address space is allocated
  destroys it and rolls back both handles; the process is pushed only after all
  output writes succeed (`kernel/src/syscalls/processes.rs`).
- **Cross-process thread resume and termination.** `Thread` handles carry
  `(pid, tid)`, so `NtResumeThread` resumes a suspended child's main thread from
  the parent (`kernel/src/syscalls/threads.rs`). `NtTerminateProcessEx` resolves
  a process handle in the caller's table, records the exit status, marks every
  target thread Exited and wakes waiters system-wide; `kernel32!TerminateProcess`
  routes real handles through it (`kernel32/src/lib.rs`, `syscalls/processes.rs`).
- **Reclamation.** `memory::teardown::destroy_space` frees every user frame,
  page table and the PML4 root below slot 0. `syscalls::reap::finish_syscall`
  runs after the scheduler switched to the next process's CR3: exits release
  non-current exited processes' address spaces, allocations, modules and handle
  tables, then drop zombie entries once no `Handle::Process`/`Handle::Thread`
  and no blocked wait target names their PID; `current_idx` is adjusted when an
  earlier table entry is removed (`memory/teardown.rs`, `syscalls/reap.rs`).
- **Close-during-wait (deviation D10).** `NtClose` wakes every thread of the
  calling process blocked on a wait created from that handle with
  `STATUS_INVALID_HANDLE`; no waiter outlives its handle. No object reference
  counting exists (deviation D11): zombies are pinned by handles and blocked
  wait targets until released.
- **Kernel32 wrappers.** `CreateProcessA` forwards creation flags, converts the
  ANSI application name to the UTF-16 path contract (NULL → default
  `Apps/child.exe`) and fills `PROCESS_INFORMATION` with both handles in the
  caller's table; `TerminateProcess` terminates real child handles via
  `NtTerminateProcessEx` and returns `ERROR_INVALID_HANDLE` for wrong-kind or
  stale handles (`crates/wincompat/kernel32/src/{lib,threads}.rs`).
- **Tests.** `userland/samples/conformance_proc.c` now runs handle-generation,
  stale/duplicate/reused handle, image-path, K3 regression (`spawn_*`),
  suspended-child resume/wait, external termination, multi-object process
  waits, close-during-wait and 65 spawn/wait/close cycle checks, and prints
  `LIFECYCLE_OK` on success; `LIFECYCLE_OK` is in `REQUIRED_MARKERS`.

Documented deviations: D10 (close-during-wait abandons the wait immediately)
and D11 (no object reference counting); D4a (`auto-reset` consumption on signal)
now lives in `sched/wake.rs`. The former process-lifecycle D1 limitation (child
thread handle in the child's table) is resolved; D1 in the compatibility matrix
is the unrelated `NtWriteFile` stdin-console behavior.

## Checklist

- [x] Document process and thread state machines. — Thread states (`Running`,
  `Ready`, `Suspended`, `Blocked`, `Exited`) are defined in
  `kernel/src/sched/thread.rs`; process state is derived (runnable while any
  thread is Ready/Running, exited when all threads are Exited). Documented in
  `docs/internal/subsystems/scheduler.md` and the process contract in
  `docs/public/api-reference.md`.
- [x] Document handle table ownership and generation/stale-handle strategy. —
  `docs/internal/subsystems/scheduler.md`, `docs/public/api-reference.md`
  (handle table bullet and `NtClose` row), implementation in
  `kernel/src/win/handles.rs`.
- [x] Test invalid, duplicate, closed, and reused handles. —
  `conform:lifecycle_stale_wait/error`, `lifecycle_stale_setevent`,
  `lifecycle_double_close`, `lifecycle_reuse_generation/live/stale_wait/
  stale_error`, `lifecycle_distinct_handles`; cross-handle proof in
  `lifecycle_terminate_wrong_kind/stale`.
- [x] Test thread exit, process exit, waiters, and suspended-thread resume. —
  `conform:spawn_wait_process`, `lifecycle_suspended_thread_timeout/
  process_timeout/resume_first/resume_second/wait_thread/wait_process/
  resume_exited`, `lifecycle_terminate_process/thread_signaled/resume_exited`,
  plus all earlier thread checks.
- [x] Test lifecycle transitions while threads are concurrently runnable,
  blocked, awakened and terminated; record scheduler assumptions for TASK-13. —
  `conform:lifecycle_close_worker_not_started/worker_result/worker_error` uses
  a worker thread blocked on an event while the parent closes the handle;
  `lifecycle_wmo_waitany_process`/`waitall_process` block the parent while a
  child runs and exits. Cooperative scheduling assumptions and TASK-13 limits
  are recorded in `docs/internal/subsystems/scheduler.md` ("Known limits and
  documented deviations") and `architecture-overview.md`.
- [x] Test wait-any, wait-all, timeout, and object deletion races. —
  `conform:lifecycle_wmo_waitany_process` (WaitAny on event + child process),
  `lifecycle_wmo_waitall_process` (WaitAll on child process + thread),
  `lifecycle_wmo_process_poll` (zero-timeout poll), `lifecycle_close_*`
  (handle deletion while blocked), plus existing `wmo_waitall_blocking`,
  `wmo_waitany_blocking`, `wait_single_poll_*`. Deterministic at the
  cooperative scheduler boundaries; timer-driven race coverage is TASK-13.
- [x] Ensure process termination reclaims address space, stacks, TEBs, handles,
  and object references. — `memory/teardown.rs::destroy_space` frees the PML4
  slot-0 subtree (page tables and all user frames including stacks/TEBs);
  `syscalls/reap.rs::finish_syscall` clears allocations, modules, handles and
  drops zombie entries when unreferenced. `conform:lifecycle_spawn_cycle_*`
  spawns, waits and closes 65 children, exceeding the 64-process cap.
- [x] Replace hardcoded child image selection with a validated contract (or
  explicitly defer it). — Implemented in `kernel/src/syscalls/image.rs`;
  tested by `conform:lifecycle_image_not_exe`, `lifecycle_image_traversal`,
  `lifecycle_image_empty`, `lifecycle_image_missing`, `lifecycle_flags_invalid`,
  `lifecycle_image_failed_outputs`.
- [x] Run lint and BIOS/UEFI QEMU tests. — `cargo run -p xtask -- lint` passed;
  `cargo run -p xtask -- test` (BIOS) and `cargo run -p xtask -- test
  --firmware uefi` both passed with `LIFECYCLE_OK`, `CONFORM_ALL_OK`,
  `CHILD_OK`, `USER_EXIT_OK` and QEMU exit code 33. Logs:
  `E:\opencode\tmp\task06\lint-final.log`, `bios-final.log`, `uefi-final.log`.
- [x] Update compatibility documentation. — `docs/public/api-reference.md`,
  `docs/public/architecture-overview.md`, `docs/internal/subsystems/
  scheduler.md`, `docs/internal/subsystems/memory.md`,
  `docs/internal/subsystems/kernel.md`, `README.md`, `CHANGELOG.md`.

## Verification

- `cargo run -p xtask -- lint` — `[lint] checked 116 source files: OK`.
- `cargo run -p xtask -- test` (BIOS) — serial contains `LIFECYCLE_OK`,
  `CONFORM_ALL_OK`, `CHILD_OK`, `USER_EXIT_OK`; `[xtask] QEMU exit code: 33`;
  `[xtask] test passed: all markers present, exit code 33`.
- `cargo run -p xtask -- test --firmware uefi` — same markers and QEMU exit
  code 33.

## Objective

Define correct ownership and cleanup for processes, threads, waitable objects, and handles before broadening the process API.

## Scope

- Remove the hardcoded child executable path from the process-creation contract; design explicit image/path input and validation.
- Specify handle allocation, pseudo-handles, access rights, close behavior, object lifetime, and stale-handle rejection.
- Specify thread/process states and legal transitions.
- Review wait-any/wait-all semantics, timeout units, termination wakeups, and cleanup.
- Define synchronization object ownership and process isolation.
- Record the scheduling contract needed for correct lifecycle transitions; advanced timer preemption, run-queue policy, CPU affinity and SMP scheduling are scoped to TASK-13 rather than duplicated here.

## Acceptance criteria

Lifecycle transitions and cleanup are deterministic; no dangling handles, leaked process resources, or permanently blocked waiters occur in the tested cases.

## Out of scope

Full Windows Object Manager, APC delivery, or full NT process semantics. Scheduler performance optimization, timer-driven preemption and SMP are handled by TASK-13.
