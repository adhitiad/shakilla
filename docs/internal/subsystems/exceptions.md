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
| `0x14` | `NtAddVectoredExceptionHandler` | Registers a VEH handler; returns handler address as handle value. |
| `0x15` | `NtRemoveVectoredExceptionHandler` | Removes a previously registered VEH handler. |
| `0x16` | `NtExceptionComplete` | Called by VEH trampoline; reports handler disposition. |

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