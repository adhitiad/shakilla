# 2026-12-22 K1/K2/K3 Wait and Lifecycle Fix Batch

- Branch: `fix/k1-k2-k3-wait-lifecycle` (stacked on `task-05-syscall-boundary-audit` @ `37deb9b`)
- Scope: the three wait/lifecycle defects recorded by the TASK-03 compatibility
  audit and re-confirmed by the 2026-12-22 codebase review (K1 blocking
  multi-object wake, K2 timeout sign/poll convention, K3 child-process
  lifecycle). Previously owned by TASK-06; the remaining TASK-06 scope is
  recorded in its task file.

## Design note

### K1 — blocking multi-object wake

Root cause: `wake_handle` only matched `WaitObject.handle` (single-object
waits) and ignored the `handles` array, so `SetEvent`/thread exit never
released a thread blocked in `NtWaitForMultipleObjects`; with an infinite
timeout and no other runnable thread the scheduler silently ended the run
(`exit_process(0)`).

Fix: `wake_handle` (`kernel/src/sched/mod.rs`) evaluates every blocked waiter
in two passes:

1. Immutable evaluation — for each Blocked thread, decide whether its wait is
   satisfied (single handle, or WaitAll/WaitAny over the handles array) and
   compute the resume value (`WAIT_OBJECT_0` for WaitAll, `WAIT_OBJECT_0 +
   first index` for WaitAny, `STATUS_SUCCESS` for single-object).
2. Mutation — flip satisfied waiters to Ready, store the resume status in
   their saved frames, clear `wait`.

### K2 — timeout convention (resolves deviations D2/D3)

Root cause: `kernel32` passed `ms * 10000` as a positive value which the
kernel interpreted as absolute PIT ticks, and zero meant "no deadline"
(infinite wait) instead of poll.

Fix: `kernel32/src/threads.rs` sends a negative relative value
(`wrapping_mul(10_000).wrapping_neg()`). The kernel decoder
(`kernel/src/syscalls/waits.rs::wait_deadline`) follows the NT convention:
negative = relative interval converted to ticks-from-now (minimum 1 tick),
zero = poll (deadline already reached), positive = absolute PIT ticks,
null = infinite.

### K3 — child-process lifecycle

Root cause: a child's `ExitProcess` ended the whole run because
`NtTerminateProcess(CURRENT_PROCESS)` tore down every process, process handles
were not waitable, `NtTerminateProcessEx` (`0x18`) had no `ntdll` stub,
`CreateProcessA` never filled `PROCESS_INFORMATION`, and cross-process
scheduler switches left `CURRENT_PROCESS_INDEX` stale.

Fix:

- `NtTerminateProcess(CURRENT_PROCESS)` terminates only the calling process:
  its threads become Exited, threads waiting on its process handle are woken
  system-wide by `sched::wake_process`, and the dispatcher switches to another
  process when one has a runnable thread (`kernel/src/syscalls/process.rs`).
- `WaitObject.process: Option<usize>` records cross-process waits;
  `NtWaitForSingleObject` accepts process handles (satisfied when all the
  target's threads exited) and rejects them in `NtWaitForMultipleObjects` with
  `STATUS_NOT_SUPPORTED` (a blocked multi-object waiter can only be woken
  through its own process's handle table; cross-process multi-object wakes
  remain TASK-06 scope).
- The dispatcher tail persists `current_idx` back to `CURRENT_PROCESS_INDEX`
  after `schedule()`; the old CR3-write tail was removed because `schedule()`
  arms the CR3 via its `Some(root)` return.
- The last live thread's `NtExitThread` auto-terminates its process with the
  thread's exit code (`kernel/src/syscalls/threads.rs`).
- New `ntdll` stub `NtTerminateProcessEx`; `kernel32` `CreateProcessA` fills
  the 24-byte `PROCESS_INFORMATION` (`hProcess` is a valid waitable handle in
  the caller's table; `hThread` is the child-table value and is NOT usable
  from the caller — deviation D1 remains, TASK-06 scope).
- The child's main thread starts runnable (a suspended child would deadlock
  the cooperative scheduler; suspended-child resume is TASK-06 scope).

### Module split (500-line rule)

`kernel/src/syscalls/threads.rs` exceeded 500 lines after the K fixes; the
wait surface moved to the new `kernel/src/syscalls/waits.rs`
(`wait_for_single_object`, `wait_for_multiple_objects`, `wait_deadline`,
`is_handle_signaled`), keeping thread lifecycle in `threads.rs`. The
conformance suite gained `userland/samples/conformance_proc.c` (K3 spawn
checks), linked into `Apps/hello.exe` by xtask.

## Verification

- `cargo run -p xtask -- lint`: OK, 112 source files.
- `cargo clippy` on `shakilla-kernel`, `ntdll`, `kernel32`, `shakilla-pe`,
  `shakilla-abi`, `xtask`: no errors (only pre-existing warnings).
- `cargo run -p xtask -- test` (BIOS) and `-- test --firmware uefi`: both
  pass with every `REQUIRED_MARKERS` entry present, including the new
  `CHILD_OK`, plus `CONFORM_ALL_OK`, `STDIN_OK`, `USER_EXIT_OK`, and QEMU
  exit code 33. Logs: `E:\opencode\tmp\k123-final-bios.log`,
  `E:\opencode\tmp\k123-final-uefi.log` (temporary; not part of the repo).
- New conformance checks (all passing): `wait_single_poll_unsignaled`,
  `wait_single_poll_signaled`, `wmo_waitall_blocking`,
  `wmo_waitany_blocking`, `wmo_process_handle_rejected`,
  `wmo_process_handle_error`, `spawn_create`, `spawn_process_handle`,
  `spawn_wait_process`, `spawn_close_process`, `spawn_process_id`,
  `spawn_thread_id`, `spawn_parent_stdout_alive`.
- Debugging note: the first BIOS run after the K fixes failed with
  `CONFORM_ALL_OK`/`CHILD_OK` missing while `USER_EXIT_OK`/exit 33 still
  passed — the scheduler end-run trap. Temporary diagnostics
  (`SCHED_INNER_DIAG`, `CREATE_PROC_DIAG`) showed the parent blocked on
  `handle=539` (the child's process handle) with `process=Some(1)` while the
  child had already exited: `block()` ran its own `schedule_inner` loop,
  which ended the run inside the parent instead of returning to dispatch's
  `schedule()`. Fix: `block()` now only marks the thread Blocked; dispatch's
  `schedule()` performs the single scheduling decision and may switch
  processes. The diagnostics were removed before the final runs (also
  resolving the TASK-05 audit observation T5-14 about redundant double
  scheduling).

## Status

K1, K2, K3 fixed and verified on both firmwares. TASK-06 remainder recorded
in `docs/internal/in-progress/TASK-06-process-thread-and-handle-lifecycle.md`:
cross-process thread handles (D1), suspended-child resume, zombie process
cleanup, multi-object process waits, handle close-during-wait semantics.