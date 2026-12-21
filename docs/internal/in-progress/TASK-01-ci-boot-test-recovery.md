# TASK-01 — CI BIOS/UEFI Boot-Test Recovery

- Priority: P0
- Status: Done — PR #1 merged into `main`; evidence: CI run 50759500108 green on BIOS + UEFI (exit code 33), design note in `processing/task-01-ci-boot-test-recovery.md`, close-out recorded in `../done/README.md`
- Audit: A-01
- Depends on: none
- Design note: [processing/task-01-ci-boot-test-recovery.md](../processing/task-01-ci-boot-test-recovery.md)
- Branch: `task-01-ci-boot-test-recovery`

## Objective

Restore a deterministic, diagnosable end-to-end QEMU test for BIOS and UEFI. Do not weaken the guest success contract to make CI green.

## Scope

- Reproduce the latest BIOS and UEFI failures independently.
- Capture complete guest serial output, QEMU stderr, host command, firmware path, and exit/timeout status on every failure.
- Separate native-QEMU and WSL execution paths in logs and CI matrix.
- Make stdin/key injection deterministic or remove it from the baseline test if it is not required by the tested sample.
- Preserve required success markers and QEMU isa-debug-exit code 33.
- Verify firmware assets and QEMU versions in CI.

## Checklist

- [x] Reproduce BIOS failure locally or in an isolated CI job.
- [x] Reproduce UEFI failure independently.
- [x] Identify root cause from logs; do not assume it is the input path.
- [x] Add failure diagnostics and artifact upload.
- [x] Fix the underlying runner or guest defect.
- [x] Run `cargo run -p xtask -- lint`.
- [x] Run `cargo run -p xtask -- test` and capture serial log + exit code 33.
- [x] Run `cargo run -p xtask -- test --firmware uefi` and capture serial log + exit code 33.
- [x] Confirm GitHub Actions BIOS and UEFI jobs are green.
- [x] Update README and audit with the observed evidence.

## Evidence

- GitHub Actions run [50759500108](https://github.com/adhitiad/shakilla/actions/runs/50759500108)
  on branch `task-01-ci-boot-test-recovery` (merge `e7836b5`): **all jobs green**.
  - `Lint and clippy` ✓ (24s)
  - `Boot test (bios)` ✓ (1m51s) — native QEMU path, serial log shows
    `STDIN_READY` → `STDIN_OK` → `USER_EXIT_OK`, QEMU exit code 33.
  - `Boot test (uefi)` ✓ (2m7s) — native QEMU path, "all markers present,
    exit code 33".
  - Artifacts `evidence-bios` / `evidence-uefi` now carry `target/serial.log`
    and `target/qemu-stderr.log` (0 bytes on the green run, as expected).
- Root cause confirmed by experiment (QEMU 10.2.1 in WSL, instrumented kernel,
  since reverted): the native command line without a COM2 chardev reads byte
  `0xFF` from the floating bus (`STDIN_DBG: byte=0xff spins=0`); with the
  chardev and an injected `h`, the guest reports `byte=0x68` and `STDIN_OK`.
  Details in the design note.
- `cargo run -p xtask -- lint`: 89 source files OK (qemu.rs split into
  `qemu/{mod,native,wsl,stdin}.rs`, all well under 500 lines).
- `cargo run -p xtask -- test` (WSL path, BIOS): `STDIN_OK`, QEMU exit code 33.
- `cargo run -p xtask -- test --firmware uefi` (WSL path): `STDIN_OK`, QEMU
  exit code 33.

## Pre-fix failure record

Every CI run from the introduction of the workflow up to `d71081e` failed both
boot-test jobs with the same deterministic signature (guest healthy, exit 33):

```txt
STDIN_READY
STDIN_FAIL
[xtask] QEMU exit code: 33
Error: serial log contains failure markers: STDIN_FAIL
```

The local WSL path passed all along, which is why the defect was invisible
during development: CI is the only place the native QEMU path runs. Root cause
and the confirming experiment are documented in the design note.

## Acceptance criteria

Both firmware tests pass without reducing required markers or suppressing failure output. A failed run must retain enough artifacts to identify whether the fault is in the guest, QEMU, firmware, or host runner.

## Out of scope

Adding new Windows APIs, drivers, or kernel features.
