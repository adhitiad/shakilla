# Scheduler and Threads

## Model

- Shakilla runs one or more processes, each with one or more user threads.
- Each thread owns a kernel object (handle from `0x200`), a user stack, a TEB
  and a saved `SyscallFrame` user context.
- Each process owns an address space (PML4 root), a handle table, thread list
  and allocations. Processes are stored in a global table keyed by a stable
  PID allocated from `NEXT_PID`; `CURRENT_PROCESS_INDEX` selects the running
  one. Handles and wait targets use PIDs and `(pid, tid)` pairs, never table
  indices, so they survive table compaction and reaping.
- Process state is derived: a process is runnable while any thread is
  `Ready`/`Running`, and exited once every thread is `Exited` (its exit status
  recorded by the terminating syscall). Thread states are `Running`, `Ready`,
  `Suspended`, `Blocked` and `Exited`. `NtResumeThread` moves `Suspended →
  Ready`; blocking moves `Running → Blocked`; wakeups move `Blocked → Ready`;
  process termination marks every thread `Exited`.
- Handle table (TASK-06): per-process slots keyed by `0x200 + index` in the low
  16 bits with a 16-bit generation in the high bits (`win/handles.rs`). Closing
  removes the object and advances the generation, so stale values are rejected
  and a reused slot yields a different handle value. Close-during-wait wakes
  same-process waiters created from that handle with `STATUS_INVALID_HANDLE`
  (deviation D10). There is no object reference counting (deviation D11).
- Scheduling is cooperative and syscall-bound preemptive: a thread yields
  when it blocks, exits, calls `NtYieldExecution`, or when its 3-tick quantum
  expires at a syscall boundary. There is no timer-driven context switch inside
  arbitrary ring-3 code yet.
- A context switch copies the selected thread's saved `SyscallFrame` into the
  current frame; the syscall entry stub restores it and executes `SYSRET`.
  `set_next_user_gs` prepares `GS_BASE`/`KERNEL_GS_BASE` so the epilogue
  `swapgs` installs the new thread's TEB.
- When the current process has no runnable threads, the scheduler switches to
  another process, swapping CR3 (PML4 root) to change address spaces. During
  process termination, another process counts as runnable if it has a `Ready`
  thread or a `Blocked` thread with a deadline, so timed waits let the
  scheduler wait instead of ending the run early (`syscalls/process.rs`).
- `NtCreateProcess` gives the caller both a process handle and a thread handle
  for the child's main thread in the caller's own handle table. Suspended
  children (`CREATE_PROCESS_SUSPENDED`) stay unsignaled and are not scheduled
  until the parent calls `ResumeThread` on that handle.

## Wait and wake model (`sched/thread.rs`, `sched/wake.rs`)

- Every waitable handle resolves at block time to a stable target:
  `WaitTarget::Process(pid)` (signaled when the process exited),
  `WaitTarget::Thread { pid, tid }` (signaled when that thread is `Exited`) or
  `WaitTarget::Event { pid, handle }` (signaled when the event is signaled;
  the full generation-tagged handle value is part of the target so a reused
  slot never aliases it). `WaitObject` stores up to 64 targets, the original
  handle values (`sources`) for close-during-wait, `wait_all`, an optional
  absolute PIT deadline and the `resume_status` written on timeout.
- `NtWaitForSingleObject` and `NtWaitForMultipleObjects` first evaluate the
  targets with `wake::evaluate`; immediate satisfaction returns
  `WAIT_OBJECT_0` (WaitAll) or `WAIT_OBJECT_0 + index` and consumes an
  auto-reset event through `wake::consume_auto_reset`. Unsatisfied waits block
  the thread.
- Any event signal, thread exit or process exit calls
  `sched::wake::wake_waiters(processes)`, which scans every blocked thread in
  every process. `wake::evaluate` runs immutably over all targets first; the
  collected threads are then moved to `Ready` with `wait = None` and the
  resume status written into their saved frame (`STATUS_TIMEOUT` for timed
  waits, `STATUS_INVALID_HANDLE` when a target became invalid, otherwise the
  wait result). This covers same-process and cross-process child handles and
  mixed multi-object sets (K1/K3/TASK-06).
- Timed waits and `NtDelayExecution` (a deadline-only `WaitObject` with no
  targets) are woken by `schedule` when the PIT tick reaches the deadline; the
  scheduler halts around `HLT` until the nearest deadline only when no thread
  in any process is runnable.
- Closing a handle removes it from the table and then wakes every thread of
  the calling process whose blocked wait lists that handle in `sources` with
  `STATUS_INVALID_HANDLE` (deviation D10; no object reference counting keeps
  the object alive past close).
- Exited processes become zombies. After the scheduler selects the next
  process and loads its CR3, `syscalls::reap::finish_syscall` frees the exited
  process's address space (`memory/teardown.rs::destroy_space`), clears its
  allocations, modules and handles, and drops the table entry once no
  `Handle::Process`/`Handle::Thread` and no blocked wait target still names its
  PID (deviation D11). The 64-process cap therefore bounds live processes, not
  total spawns (the lifecycle suite runs 65 spawn/wait/close cycles).

## Thread entry and exit

- `SYSRET` clobbers RCX with the user RIP, so new threads start at
  `ntdll!RtlUserThreadStartThunk`: start address is passed in `R8`, parameter
  in `R10`; the thunk moves `R10` to `RCX` and jumps to `R8` following the
  Windows x64 function convention.
- When the thread function returns, the saved return address is
  `ntdll!RtlUserThreadStart`, which forwards `EAX` to `NtExitThread`.
- `NtExitThread` marks the thread Exited, wakes waiters on its handle
  system-wide through `sched::wake::wake_waiters` and reschedules. When the
  calling thread was the process's last live thread, the process itself
  terminates with the thread's exit code (K3): process-handle waiters wake
  system-wide and, if no other process has a runnable thread, the run ends.

## Syscalls

| SSN | Name | Notes |
| --- | --- | --- |
| `0x00` | `NtTerminateProcess` | `CURRENT_PROCESS` only; marks every thread Exited, wakes waiters system-wide, switches to another runnable process or ends the run. |
| `0x03` | `NtClose` | Closes a generation-tagged handle; bump generation, wake same-process waiters created from it with `STATUS_INVALID_HANDLE`. |
| `0x08` | `NtCreateThread` | Maps a 1 MiB user stack (or requested page-aligned size up to 16 MiB) and a TEB, queues Ready or Suspended (`CREATE_SUSPENDED`). Returned handle names `(pid, tid)`. |
| `0x09` | `NtExitThread` | Terminates the calling thread, wakes waiters system-wide, reschedules; the last live thread terminates the process (K3). |
| `0x0A` | `NtWaitForSingleObject` | Waits on a thread, event or process handle; target resolved at block time. Timeout in 100 ns units (NT convention, K2: negative relative, zero poll, positive absolute PIT ticks, null infinite). |
| `0x0D` | `NtYieldExecution` | Gives another Ready thread the CPU. |
| `0x0F` | `NtCreateEvent` | Manual- or auto-reset event, generation-tagged handle. |
| `0x10` | `NtSetEvent` | Signals the event and calls `wake_waiters`; an auto-reset event is consumed on signal even without a waiter (deviation D4a). |
| `0x11` | `NtResetEvent` | Clears event state. |
| `0x12` | `NtResumeThread` | Moves a `Suspended` thread to `Ready` (including a suspended child's main thread through the parent-owned handle); returns previous suspend count (0 or 1, deviation D7). |
| `0x13` | `NtWaitForMultipleObjects` | Waits on 1..=64 thread, event or process handles; `WaitAll` waits for all, otherwise any one. Timeout semantics follow K2. Process handles are accepted; targets are evaluated by `wake::evaluate` and woken system-wide by `wake_waiters`. |
| `0x17` | `NtCreateProcess` | Validates the UTF-16 image path (`syscalls/image.rs`), loads the initramfs PE into a new address space, installs process and main-thread handles in the caller's table, and starts the main thread Ready or Suspended. Failures roll back the address space and handles. |
| `0x18` | `NtTerminateProcessEx` | Terminates a process by a process handle in the caller's table (wrong-kind/stale → `STATUS_INVALID_HANDLE`); marks all its threads Exited and wakes waiters system-wide. Reachable through `kernel32!TerminateProcess`, tested by `lifecycle_terminate_*`. |

## User-mode wrappers

`kernel32.dll` exports `CreateThread`, `ExitThread`, `WaitForSingleObject`,
`WaitForMultipleObjects`, `SwitchToThread`, `CreateEventA/W`, `SetEvent`,
`ResetEvent`, `ResumeThread`, `CreateProcessA` and `TerminateProcess` through
`ntdll.dll` stubs. `ResumeThread` and the already-signaled
`WaitForMultipleObjects` case are exercised by the QEMU test sample
(`RESUME_THREAD_OK`, `WAIT_MULTI_OK`). TASK-03 fixed two defects in this area:
the syscall epilogue returned the SSN instead of the NTSTATUS in `RAX` (every
immediate result looked like a small positive "status"), and `kernel32` matched
`STATUS_TIMEOUT` (success severity, `0x102`) only after the `>= 0` arm, so timed
waits reported `WAIT_OBJECT_0`.

The K-fix batch and TASK-06 resolved the former K1–K3 defects:

- **K1 (fixed):** `sched::wake::wake_waiters` evaluates every blocked waiter —
  single- and multi-object — in two passes: `wake::evaluate` decides which
  waiters are satisfied (`WaitAll`: all handles signaled; `WaitAny`: any one,
  resume value `WAIT_OBJECT_0 + first index`), then `wake_waiters` flips them
  to Ready and stores the resume status in their saved frames. The scan covers
  all processes, so cross-process child handles work in single- and
  multi-object waits.
- **K2 (fixed):** `kernel32` wait wrappers send negative relative timeouts
  (`ms × 10000`, negated); the kernel decodes negative = relative ticks from
  now, zero = poll, positive = absolute PIT ticks (NT convention), null =
  infinite.
- **K3 (fixed, completed by TASK-06):** `NtTerminateProcess(CURRENT_PROCESS)`
  terminates only the calling process; process handles are waitable via
  `NtWaitForSingleObject` and `NtWaitForMultipleObjects`; cross-process wakes go
  through `sched::wake::wake_waiters`; the dispatcher persists `current_idx`
  back to `CURRENT_PROCESS_INDEX` after `schedule()`, so cross-process switches
  no longer leave it stale; the last-thread `NtExitThread` auto-terminates its
  process; `NtTerminateProcessEx` is exported and tested; `CreateProcessA`
  forwards creation flags, converts the ANSI image path to the UTF-16 contract,
  and fills `PROCESS_INFORMATION` with both `hProcess` and `hThread` in the
  caller's handle table. The former limitation that `hThread` belonged to the
  child table is resolved.

## Known limits and documented deviations

- No priority scheduling, no CPU affinity, no object reference counting
  (deviation D11), no timer-driven preemption inside user code.
- Per-thread FPU/SSE and TLS callbacks are not fully covered; TLS slots use
  the custom `NtTls` syscall (`0x0E`).
- The PIT tick checks only run at syscall boundaries, so pure user compute
  loops are not preempted until the next syscall.
- Close-during-wait (deviation D10) abandons a blocked wait immediately with
  `STATUS_INVALID_HANDLE` instead of keeping the closed object referenced until
  it is signaled.
- Auto-reset events are consumed on signal even without a waiter (deviation
  D4a).
