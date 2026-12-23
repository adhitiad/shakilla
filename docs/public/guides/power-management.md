# Shakilla Power Management Guide (Sleep / Lock / Restart)

**Status:** Planned — not implemented. No kernel, driver, or userland code exists yet.

## Scope

Shakilla plans to support system sleep, workstation lock, and restart, built on ACPI power-state discovery and driver suspend/resume hooks.

## ACPI power states (TASK-15)

- ACPI tables (FADT, DSMT) are parsed to discover supported sleep states: S1, S3, S4/S5.
- The ACPI reset register (or PCI reset) is used for restart.
- Each supported state is recorded per device; unsupported states are explicitly marked Unsupported.

## Driver suspend/resume (TASK-15)

Every driver gets `suspend` and `resume` hooks in the driver lifecycle contract:

- On sleep: driver quiesces its device, flushes caches, and enters a low-power state.
- On wake: driver restores device state and resumes normal operation.
- Timeout and failure-path tests are required per driver.

## System sleep (tidur) (TASK-15)

1. Save CPU/context state.
2. Flush storage caches (dirty pages to media).
3. Put devices into low-power states.
4. Enter the selected ACPI sleep state.
5. Resume on wake event (keyboard, timer, power button).

## Workstation lock (kunci) (TASK-24 / TASK-25)

- Lock screen on Win+L or idle timeout.
- Session lock requires re-authentication to unlock.
- Lock does **not** sleep or restart the system.

## Restart (restart) (TASK-15 / TASK-25 / TASK-49)

1. Flush all dirty pages to media before reboot.
2. Invoke the ACPI reset register or PCI reset for a clean reboot.
3. Restart time is measured separately from cold boot (TASK-49).

## Hibernation (S4)

Hibernation (S4 disk sleep) is a **separate scope** from S3 sleep and is not part of the initial sleep support.

## Windows API mapping (TASK-25)

| Win32 API | Maps to |
|-----------|---------|
| `SetThreadExecutionState` | TASK-15 sleep primitives |
| `SetSuspendState` | ACPI sleep state entry (S1/S3) |
| `LockWorkStation` | TASK-24 lock screen |
| `ExitWindowsEx` / `InitiateSystemShutdownEx` | ACPI/PCI reset restart |

## What is NOT implemented

- No ACPI sleep-state parsing code exists.
- No driver `suspend`/`resume` hooks exist.
- No system sleep path exists in the kernel.
- No lock screen UI exists.
- No restart path exists in the kernel or bootloader.

See `TASK-15`, `TASK-24`, `TASK-25` and `TASK-49` in `docs/internal/in-progress/` for the full task specifications.
