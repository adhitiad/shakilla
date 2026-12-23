# TASK-25 — Windows Compatibility Surface Gaps

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-03 (Windows compatibility contract), TASK-07 (filesystem), TASK-06 (process lifecycle)

## Objective
Close the documented-but-undone Windows compatibility surface that no existing task currently covers; for every item either implement it with executable evidence or document it as explicitly out of scope. No claim of general Windows parity.

## Scope
- Synchronization: mutexes/semaphores — kernel objects with lifecycle, WAIT semantics and stale-handle rejection (events/waits are already covered by TASK-03).
- Userland timers: timer objects (SetTimer/waitable timers) and timer thread integration; kernel-side timer metrics are already part of TASK-17.
- Time/date/calendar: RTC/wall-clock/calendar contract — time-of-day, date, time-zone and calendar/holiday handling for app-facing APIs. Includes world-clock support (multiple time zones, current date/time aligned to a reference source), NTP/sync or manual time set, RTC battery-backed persistence, and UTC/local time conversion per Windows FILETIME/SYSTEMTIME semantics.
- IPC consumers beyond process creation: pipes, mailslots, memory-mapped files — explicitly deferred by TASK-07 with no follow-up task.
- Persistent Windows registry: decide implement-vs-defer; the current in-memory key-value store (`NtCreateKey`/`NtSetValueKey`/`NtQueryValueKey`) is not the full Windows registry.
- Fibers/APCs: decide implement-vs-document as out of scope (explicitly excluded today in TASK-06).
- Power management APIs: `SetThreadExecutionState`, `SetSuspendState` (sleep/tidur), `LockWorkStation` (kunci/lock), `ExitWindowsEx`/`InitiateSystemShutdownEx` (restart/shutdown) — each mapped to the hardware primitive owned by TASK-15 (ACPI sleep/reset) or TASK-24 (lock screen). Implement with executable evidence or mark explicitly out of scope.
- App-layer surfaces layered on existing drivers: audio/speech (voice I/O), print/scan path — software scope, not a driver class; device discovery stays with TASK-15.

## Checklist
- [ ] Agree the IPC/sync/time/registry contract and bounded scope per item.
- [ ] Implement or explicitly mark out of scope each item: mutexes/semaphores, userland timers, time/date/calendar, pipes/mailslots/memory-mapped files, persistent registry, fibers/APCs.
- [ ] Implement or explicitly mark out of scope time services: RTC read/write, wall-clock, time-zone database, world-clock (multiple zones), NTP/manual sync, current date/time alignment, UTC↔local conversion (FILETIME/SYSTEMTIME).
- [ ] Implement or explicitly mark out of scope power-management APIs: sleep/tidur (`SetSuspendState`), lock/kunci (`LockWorkStation`), restart/shutdown (`ExitWindowsEx`/`InitiateSystemShutdownEx`), execution-state (`SetThreadExecutionState`).
- [ ] Design the audio/speech and print/scan app-layer surfaces on top of TASK-15's device support, with executable evidence.
- [ ] Update api-reference.md to record every decision with evidence or a documented deferral.
- [ ] Update the workload register and roadmap with the verified contract.

## Acceptance criteria
Every item on the documented unsupported list has either a concrete implementation path with executable evidence or an explicit, documented out-of-scope decision; timers, IPC, registry and time/date/calendar are never left undocumented; no app-layer surface is described as working before it is exercised.

## Out of scope
Full Windows Object Manager parity (NT ACL/access-control model, fibers, APC delivery — decide, do not implement), and general "Windows compatibility" claims.
