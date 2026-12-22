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
  reschedules; when no thread remains in the current process, another process
  is selected. When no process has runnable threads, the run ends.

## Syscalls

| SSN | Name | Notes |
| --- | --- | --- |
| `0x08` | `NtCreateThread` | Maps a 1 MiB user stack (or requested page-aligned size up to 16 MiB) and a TEB, queues Ready or Suspended (`CREATE_SUSPENDED`). |
| `0x09` | `NtExitThread` | Terminates calling thread, wakes waiters, reschedules. |
| `0x0A` | `NtWaitForSingleObject` | Waits on a thread or event handle; timeout in 100 ns units (negative relative, positive absolute, null/zero infinite). |
| `0x0D` | `NtYieldExecution` | Gives another Ready thread the CPU. |
| `0x0F` | `NtCreateEvent` | Manual- or auto-reset event. |
| `0x10` | `NtSetEvent` | Signals event, wakes blocked threads; auto-reset consumed by first waiter. |
| `0x11` | `NtResetEvent` | Clears event state. |
| `0x12` | `NtResumeThread` | Moves a `Suspended` thread to `Ready`; returns previous suspend count (0 or 1). |
| `0x13` | `NtWaitForMultipleObjects` | Waits on up to 64 handles; `WaitAll` waits for all, otherwise any one. Timeouts use PIT ticks. |
| `0x17` | `NtCreateProcess` | Creates a new process with its own address space; loads a PE from initramfs; creates main thread in Ready or Suspended state. |
| `0x18` | `NtTerminateProcessEx` | Terminates a process by handle; if current process, switches to another runnable process. |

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

Remaining known defects (compatibility matrix K1–K3, owned by TASK-06):

- A thread that actually **blocks** in `NtWaitForMultipleObjects` is never
  woken: `wake_handle` only matches `WaitObject.handle` (single-object
  waits) and ignores the `handles` array.
- `kernel32` passes wait timeouts as positive 100 ns values, which the
  kernel interprets as absolute PIT ticks; Windows uses negative relative
  values. `WaitForSingleObject(h, 0)` waits infinitely instead of polling.
- `CreateProcessA` is dormant and never spawns a child; a child's
  `ExitProcess` would end the whole run because per-process termination
  (SSN `0x18`) has no `ntdll.dll` stub.

## Known limits

- No priority scheduling, no CPU affinity.
- `block()` schedules via `schedule_inner`, and dispatch then calls
  `schedule()` again for the handler's `Outcome::Scheduled` — a redundant
  double scheduling. It is harmless today (the loaded thread is briefly
  marked Ready and reloaded, or another Ready thread runs first) but should
  be cleaned up when wait-lifecycle work lands (TASK-06, TASK-05 audit).
- Per-thread FPU/SSE and TLS callbacks are not fully covered; TLS slots use
  the custom `NtTls` syscall (`0x0E`).
- The PIT tick checks only run at syscall boundaries, so pure user compute
  loops are not preempted until the next syscall.
- `child.exe` created by `CreateProcess` may not get CPU time before the
  parent calls `ExitProcess`, which terminates all processes.