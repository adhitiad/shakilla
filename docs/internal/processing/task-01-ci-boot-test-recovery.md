# TASK-01 Design Note — CI BIOS/UEFI Boot-Test Recovery

- Task: [TASK-01](../in-progress/TASK-01-ci-boot-test-recovery.md)
- Audit: [A-01](../audit/2026-12-21-repository-baseline.md)
- Branch: `task-01-ci-boot-test-recovery`
- Status: implemented and verified — CI run 50759500108 green on both
  firmwares (native path), local WSL path green as well

## Problem

Every CI run since the workflow was introduced fails both boot-test jobs with
the same deterministic signature:

```bash
STDIN_READY
STDIN_FAIL
[xtask] QEMU exit code: 33
Error: serial log contains failure markers: STDIN_FAIL
```

The guest itself is healthy: all required markers except `STDIN_OK` appear and
QEMU exits with code 33 via `isa-debug-exit`. Only `STDIN_FAIL` trips the
contract. The failure reproduces on `ubuntu-latest` (native QEMU) for both
firmware types and is independent of the pushed commit.

## Root cause (confirmed by experiment, not assumed)

`xtask` has two QEMU execution paths that are not equivalent:

| | COM2 device | stdin injection |
| --- | --- | --- |
| WSL (`run_wsl_capture`, dev hosts) | created via `-serial chardev:charstdin` (TCP 45458) | Python connects after `STDIN_READY`, sends `h\n` |
| Native (`run_native_capture`, CI) | **not created** (only one `-serial file:` for COM1) | QEMU monitor `sendkey h` (port 44444) |

The kernel's `read_stdin` (`kernel/src/syscalls/io.rs`) polls only COM2
(`0x2F8`/`0x2FD`). Two defects follow:

1. With a single `-serial` argument QEMU never creates the COM2 UART on the
   `pc` machine. Port `0x2F8..0x2FF` floats high: LSR reads `0xFF` (DR bit =
   1, "data ready"), RDR reads `0xFF`. The guest consumes byte `0xFF`, which
   is not `h`, and prints `STDIN_FAIL`.
2. Even with a COM2 device, monitor `sendkey` targets the keyboard (IRQ1),
   never COM2, so it can never satisfy `read_stdin`. The CHANGELOG already
   admitted "monitor sendkey injection not yet observed by guest".

Experimental evidence (QEMU 10.2.1 in WSL, BIOS image, instrumented kernel
build, since reverted):

- Native command line without COM2 chardev: `STDIN_DBG: byte=0xff spins=0` →
  `STDIN_FAIL` (matches CI exactly).
- Native command line + COM2 chardev, no injection: `LSR=0x60` (DR=0), guest
  waits correctly — no garbage, kernel is not defective.
- Native command line + COM2 chardev + `h\n` injected after `STDIN_READY`:
  `byte=0x68` → `STDIN_OK`, exit code 33.

The local WSL path passes (`STDIN_OK`, exit 33), which is why the defect was
invisible during development: CI is the only place the native path runs.

## Fix design

1. **Unify the native path with the proven WSL contract**
   (`xtask/src/qemu.rs`, split into `xtask/src/qemu/{mod,native,wsl,stdin}.rs`
   to respect the 500-line rule):
   - `run_native_capture` adds
     `-chardev socket,host=127.0.0.1,port=45458,server=on,wait=off,id=charstdin`
     and a second `-serial chardev:charstdin`, identical to the WSL path.
   - A Rust injector (`stdin.rs`) replaces the monitor `sendkey` hack: it
     waits for `STDIN_READY` in `target/serial.log` (bounded by the same
     absolute deadline as the QEMU exit wait), connects to the chardev socket,
     sends `h\n`, then waits briefly for `STDIN_OK`. Injection failures print
     a diagnostic on stderr but never abort the run; `run_test` remains the
     authoritative verdict.
   - `-monitor telnet` and `send_monitor_keys` are removed (dead weight; the
     key could never reach COM2 stdin).
   - Interactive runs (`xtask run`) get the same COM2 chardev on both paths so
     the guest always sees identical hardware and never reads a floating bus.
     No injection happens there; a human may connect to the socket manually.
2. **Failure diagnostics**
   - Native path captures QEMU stderr to `target/qemu-stderr.log` (was
     `Stdio::null()`); the WSL script surfaces its `/tmp/shakilla-qemu.err`
     on stderr and xtask stores it to the same file.
   - The WSL path also writes the parsed serial log to `target/serial.log`, so
     both paths produce the same artifacts for CI upload.
   - `xtask test` prints which execution path it uses (native vs WSL) and
     appends the last 20 lines of QEMU stderr to every failure message.
3. **CI** (`.github/workflows/ci.yml`)
   - New step verifies the QEMU binary version and that both OVMF assets exist
     before the boot test runs.
   - Artifact upload adds `target/qemu-stderr.log`.
   - GitHub-hosted runners are native-QEMU-only; WSL is the local Windows dev
     path. The matrix stays firmware-based and the execution path is printed
     in the job log, satisfying "separate native and WSL execution paths in
     logs".

## Non-goals

- No guest/kernel behavior change. The kernel correctly blocks on an empty
  COM2; the defect was runner wiring only.
- No new Windows APIs, drivers or kernel features (TASK-01 out of scope).
- Port configurability, stale-process cleanup hardening and the final input
  contract remain TASK-08 (depends on this task).

## Verification plan (all completed)

1. `cargo run -p xtask -- lint` — 89 source files OK.
2. `cargo run -p xtask -- test` (WSL path, BIOS) — `STDIN_OK`, exit code 33.
3. `cargo run -p xtask -- test --firmware uefi` (WSL path) — `STDIN_OK`,
   exit code 33.
4. Push the branch; GitHub Actions run 50759500108 — `Lint and clippy`,
   `Boot test (bios)` and `Boot test (uefi)` all green on the native path
   (`QEMU path: native (/usr/bin/qemu-system-x86_64)`, `STDIN_OK`, exit code
   33), artifacts `evidence-bios`/`evidence-uefi` carry `serial.log` and
   `qemu-stderr.log`.
5. TASK-01 checklist, architecture overview, CHANGELOG and the A-01 audit
   finding updated with the observed evidence. Task closable per the merge
   gate once the PR is merged.
