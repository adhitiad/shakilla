# TASK-01 — CI BIOS/UEFI Boot-Test Recovery

- Priority: P0
- Status: Not started
- Audit: A-01
- Depends on: none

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

- [ ] Reproduce BIOS failure locally or in an isolated CI job.
- [ ] Reproduce UEFI failure independently.
- [ ] Identify root cause from logs; do not assume it is the input path.
- [ ] Add failure diagnostics and artifact upload.
- [ ] Fix the underlying runner or guest defect.
- [ ] Run `cargo run -p xtask -- lint`.
- [ ] Run `cargo run -p xtask -- test` and capture serial log + exit code 33.
- [ ] Run `cargo run -p xtask -- test --firmware uefi` and capture serial log + exit code 33.
- [ ] Confirm GitHub Actions BIOS and UEFI jobs are green.
- [ ] Update README and audit with the observed evidence.

## Acceptance criteria

Both firmware tests pass without reducing required markers or suppressing failure output. A failed run must retain enough artifacts to identify whether the fault is in the guest, QEMU, firmware, or host runner.

## Out of scope

Adding new Windows APIs, drivers, or kernel features.
