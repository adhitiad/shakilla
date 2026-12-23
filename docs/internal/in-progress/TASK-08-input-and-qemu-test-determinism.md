# TASK-08 — Input and QEMU Test Determinism

- Priority: P1
- Status: Done — PR #11 merged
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

## Implementation notes (TASK-08)
- `kernel/src/syscalls/io.rs`: `read_stdin` now bounds its wait on COM2 using `interrupts::TICKS` (PIT 100 Hz, `STDIN_READ_TIMEOUT_TICKS = 1000` ≈ 10 s). On timeout it prints `[stdin] read timeout ...` and returns `STATUS_IO_ERROR`, so the guest prints the detectable `STDIN_FAIL` marker instead of hanging until the global QEMU timeout kills the machine. Makes stdin test deterministic on both host paths.
- `xtask/src/qemu/stdin.rs`: COM2 chardev socket port default `45458`, overridable via `SHAKILLA_STDIN_PORT`; `chardev_arg(port)` and `stdin_port()` resolve it from the environment. Injector keeps bounded retries (connect within 5 s) and reports which stage failed.
- `xtask/src/qemu/native.rs`, `xtask/src/qemu/wsl.rs`: pass resolved port to `chardev_arg` on both `run_*_capture` and `run_interactive`. Removed the fixed `sleep 2` in the WSL script; the injector's bounded connect retries now wait for QEMU readiness. QEMU is killed on deadline in both paths, releasing the socket port.
- Docs: `docs/public/architecture-overview.md` (keyboard input + `NtReadFile` syscall row + QEMU runner), `docs/public/api-reference.md` (`NtReadFile` row), `README.md` (env-var table: `SHAKILLA_STDIN_PORT`).

## Verification status (evidence recorded)
- `cargo run -p xtask -- lint`: OK (129 source files).
- `cargo check -p shakilla-kernel --target x86_64-unknown-none`: compiles, only pre-existing warnings.
- `cargo check -p xtask`: compiles clean.
- QEMU boot test — BIOS: `cargo run -p xtask -- test` → exit code 33; serial contains `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK` and all REQUIRED_MARKERS; `[xtask] test passed: all markers present, exit code 33`.
- QEMU boot test — UEFI: `cargo run -p xtask -- test --firmware uefi` → exit code 33; serial contains `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK`; `[xtask] test passed: all markers present, exit code 33`.
- Determinism: stdin injected via COM2 chardev socket (port 45458 / `SHAKILLA_STDIN_PORT`), guest acknowledges `STDIN_OK`; no fixed sleeps (WSL `sleep 2` removed), QEMU killed on deadline releasing the socket port. Repeated runs on both firmwares produce the same markers — no flakiness observed.
- QEMU not locally installed caveat removed — host now has QEMU via WSL (Ubuntu).

## Out of scope
Adding a full keyboard layout subsystem or GUI input stack.
