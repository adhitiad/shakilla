# Exceptions / Vectored Exception Handling

## Model

- User-mode exceptions (vector 0..31) are delivered to the kernel IDT handler
  (`interrupt_dispatch`).
- If the exception originated from user mode (CS.RPL == 3), the kernel first
  tries the registered vectored exception handler (VEH) dispatcher before
  treating it as fatal.
- The VEH dispatcher builds an `EXCEPTION_RECORD`, `CONTEXT` and
  `EXCEPTION_POINTERS` on the user stack, then transfers control to the first
  registered VEH handler through a trampoline page (`0xFFF0_0000`).
- The trampoline page contains `syscall; ret` and is mapped read-only +
  executable in user space.
- The handler is called with `RCX = pointer to EXCEPTION_POINTERS` (Windows
  x64 calling convention, first argument).
- After the handler returns via the trampoline (`NtExceptionComplete`), the
  kernel examines the disposition:
  - `EXCEPTION_CONTINUE_EXECUTION` (0): restore the saved user context and
    resume at the faulting instruction.
  - `EXCEPTION_CONTINUE_SEARCH` (1): try the next registered VEH handler.
  - Any other value: unhandled; terminate the process.

## Syscalls

| SSN | Name | Notes |
| --- | --- | --- |
| `0x14` | `NtAddVectoredExceptionHandler` | Registers a VEH handler; returns `STATUS_SUCCESS`. The handler address must lie inside a loaded module image (`STATUS_INVALID_PARAMETER` otherwise) — the dispatcher loads it into RIP, so arbitrary addresses are refused (TASK-05). |
| `0x15` | `NtRemoveVectoredExceptionHandler` | Removes a previously registered VEH handler; identifies it by address argument (no handle value exists). |
| `0x16` | `NtExceptionComplete` | Called by VEH trampoline; reports handler disposition. `CONTINUE_EXECUTION`/`CONTINUE_SEARCH` return `Outcome::Frame` so dispatch does not overwrite the restored user RAX. |

A fault raised while an exception is already being dispatched (for example a
VEH handler touching a bad address) is treated as fatal instead of recursing —
the dispatch path has a re-entrancy guard (`exception_context` already set →
fatal), preventing a livelock (TASK-05).

## Trampoline

- Address: `0xFFF0_0000` (one page, user-mapped).
- Contents: `syscall; ret` (machine code `0F 05 C3`).
- Permissions: `PAGE_USER | PAGE_NX` (read-only + executable, no write).
- Used by VEH handlers to report their disposition back to the kernel.

## Known limits

- No frame-based exception handling (SEH); only vectored handlers.
- No stack unwinding; the handler can only resume at the faulting instruction
  or decline.
- No kernel-mode exception handling; kernel faults are still fatal.