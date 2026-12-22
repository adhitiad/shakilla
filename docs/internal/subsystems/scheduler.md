# Scheduler and Threads

## Model

- Shakilla runs one or more processes, each with one or more user threads.
- Each thread owns a kernel object (handle from `0x200`), a user stack, a TEB
  and a saved `SyscallFrame` user context.
- Each process owns an address space (PML4 root), a handle table, thread list
  and allocations. Processes are stored in a global table;
  `CURRENT_PROCESS_INDEX` selects the running one.
- Scheduling is cooperative and syscall-bound preemptive: a thread yields
  when it blocks, exits, calls `NtYieldExecution`, or when its 3-tick quantum
  expires at a syscall boundary. There is no timer-driven context switch inside
  arbitrary ring-3 code yet.
- A context switch copies the selected thread's saved `SyscallFrame` into the
  current frame; the syscall entry stub restores it and executes `SYSRET`.
  `set_next_user_gs` prepares `GS_BASE`/`KERNEL_GS_BASE` so the epilogue
  `swapgs` installs the new thread's TEB.
- When the current process has no runnable threads, the scheduler switches to
  another process, swapping CR3 (PML4 root) to change address spaces.

## Thread entry and exit

- `SYSRET` clobbers RCX with the user RIP, so new threads start at
  `ntdll!RtlUserThreadStartThunk`: start address is passed in `R8`, parameter
  in `R10`; the thunk moves `R10` to `RCX` and jumps to `R8` following the
  Windows x64 function convention.
- When the thread function returns, the saved return address is
  `ntdll!RtlUserThreadStart`, which forwards `EAX` to `NtExitThread`.
- `NtExitThread` marks the thread Exited, wakes waiters on its handle and
  reschedules. When the calling thread was the process's last live thread, the
  process itself terminates with the thread's exit code (K3): same-process
  process-handle waiters wake and, if no other process has a runnable thread,
  the run ends.

## Syscalls

| SSN | Name | Notes |
| --- | --- | --- |
| `0x08` | `NtCreateThread` | Maps a 1 MiB user stack (or requested page-aligned size up to 16 MiB) and a TEB, queues Ready or Suspended (`CREATE_SUSPENDED`). |
| `0x09` | `NtExitThread` | Terminates calling thread, wakes waiters, reschedules; last live thread terminates the process (K3). |
| `0x0A` | `NtWaitForSingleObject` | Waits on a thread, event or process handle; timeout in 100 ns units (NT convention, K2: negative relative, zero poll, positive absolute PIT ticks, null infinite). |
| `0x0D` | `NtYieldExecution` | Gives another Ready thread the CPU. |
| `0x0F` | `NtCreateEvent` | Manual- or auto-reset event. |
| `0x10` | `NtSetEvent` | Signals event, wakes blocked threads; auto-reset consumed by first waiter. |
| `0x11` | `NtResetEvent` | Clears event state. |
| `0x12` | `NtResumeThread` | Moves a `Suspended` thread to `Ready`; returns previous suspend count (0 or 1). |
| `0x13` | `NtWaitForMultipleObjects` | Waits on up to 64 thread/event handles; `WaitAll` waits for all, otherwise any one. Timeout semantics follow K2. Process handles are rejected with `STATUS_NOT_SUPPORTED`. |
| `0x17` | `NtCreateProcess` | Creates a new process with its own address space; loads a PE from initramfs; creates main thread in Ready or Suspended state. K3: the process handle is waitable by the caller. |
| `0x18` | `NtTerminateProcessEx` | Terminates a process by handle; if current process, switches to another runnable process. Reachable from user mode since the K-fix batch (ntdll stub). |

## User-mode wrappers

`kernel32.dll` exports `CreateThread`, `ExitThread`, `WaitForSingleObject`,
`WaitForMultipleObjects`, `SwitchToThread`, `CreateEventA/W`, `SetEvent`,
`ResetEvent` through `ntdll.dll` stubs. `ResumeThread` and the
already-signaled `WaitForMultipleObjects` case are exercised by the QEMU test
sample (`RESUME_THREAD_OK`, `WAIT_MULTI_OK`). TASK-03 fixed two defects in
this area: the syscall epilogue returned the SSN instead of the NTSTATUS in
`RAX` (every immediate result looked like a small positive "status"), and
`kernel32` matched `STATUS_TIMEOUT` (success severity, `0x102`) only after
the `>= 0` arm, so timed waits reported `WAIT_OBJECT_0`.

The K-fix batch resolved the former K1–K3 defects:

- **K1 (fixed):** `wake_handle` now evaluates every blocked waiter —
  single- and multi-object — in two passes: an immutable evaluation decides
  which waiters are satisfied (`WaitAll`: all handles signaled; `WaitAny`:
  any one, resume value `WAIT_OBJECT_0 + first index`), then a mutation pass
  flips them to Ready and stores the resume status in their saved frames.
- **K2 (fixed):** `kernel32` wait wrappers send negative relative timeouts
  (`ms × 10000`, negated); the kernel decodes negative = relative ticks from
  now, zero = poll, positive = absolute PIT ticks (NT convention), null =
  infinite.
- **K3 (fixed):** `NtTerminateProcess(CURRENT_PROCESS)` terminates only the
  calling process; `NtWaitForSingleObject` accepts process handles (satisfied
  when all the target's threads exited) and cross-process wakes go through
  `sched::wake_process`; the dispatcher persists `current_idx` back to
  `CURRENT_PROCESS_INDEX` after `schedule()`, so cross-process switches no
  longer leave it stale; the last-thread `NtExitThread` auto-terminates its
  process; `NtTerminateProcessEx` has an `ntdll` stub; `CreateProcessA` fills
  `PROCESS_INFORMATION` (`hProcess` waitable, `hThread` is a child-table value
  — deviation D1).

## Known limits

- No priority scheduling, no CPU affinity.
- Per-thread FPU/SSE and TLS callbacks are not fully covered; TLS slots use
  the custom `NtTls` syscall (`0x0E`).
- The PIT tick checks only run at syscall boundaries, so pure user compute
  loops are not preempted until the next syscall.
- TASK-06 remainder: cross-process thread handles (D1), suspended-child
  resume, zombie process cleanup, multi-object waits that include process
  handles (currently rejected with `STATUS_NOT_SUPPORTED`).