# TASK-08 — Input and QEMU Test Determinism

- Priority: P1
- Status: Not started
- Audit: A-08
- Depends on: TASK-01

## Objective
Make keyboard/stdin behavior and automated input tests consistent across native QEMU and WSL-based QEMU.

## Scope
- Document the expected input device/controller path and guest-visible serial channels.
- Choose whether the baseline boot test requires stdin; keep optional interactive input in a separate test if appropriate.
- Avoid fixed sleeps and race-prone marker polling where a readiness handshake is possible.
- Make socket/monitor ports configurable and prevent stale processes/files from contaminating runs.
- Align architecture and API documentation with tested behavior.

## Checklist
- [ ] Trace keyboard initialization through IRQ handling to the user read path.
- [ ] Test native QEMU monitor injection independently.
- [ ] Test WSL socket injection independently.
- [ ] Add bounded retries and actionable timeout diagnostics.
- [ ] Verify QEMU processes are terminated and ports released on timeout.
- [ ] Add a deterministic readiness/acknowledgement handshake.
- [ ] Test repeated runs to detect flaky behavior.
- [ ] Align README, architecture overview, and API reference.
- [ ] Capture serial logs for successful and failed cases.

## Acceptance criteria
Input tests pass repeatedly on each supported host path, or input is explicitly excluded from the baseline test and marked unverified in docs.

## Out of scope
Adding a full keyboard layout subsystem or GUI input stack.
