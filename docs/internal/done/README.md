# Done

Merged and verified work. Each entry records the milestone, the verification
evidence and the date it passed the PR merge gate.

## Completed

- **Milestone 0** — boot and run a real PE32+ `hello.exe` through
  `kernel32.dll` → `ntdll.dll` → syscalls; BIOS + UEFI exit code 33.
- **Threads, events, filesystem, TLS** — cooperative/syscall-bound scheduler,
  `CreateThread`/`ExitThread`/`WaitForSingleObject`, read-only initramfs files,
  `CreateEventA`/`SetEvent`/`ResetEvent`, basic per-thread TLS; markers
  `THREAD_OK`, `THREAD_WAIT_OK`, `FS_READ_OK`, `EVENT_OK`, `TLS_OK`; BIOS +
  UEFI exit code 33; lint OK.
- **`shakilla-pe` no-alloc parser** — allocation-free PE32/PE32+ header parser
  used by the kernel loader; BIOS + UEFI exit code 33; lint OK.
- **`crates-pe-migration`** — moved `pe/` to `crates/pe/` as the first step of
  the `crates/` workspace restructure. Updated `kernel/Cargo.toml` path,
  root workspace `Cargo.toml` members, `xtask/src/lint.rs` roots, and doc
  references. BIOS + UEFI exit code 33; lint OK; `cargo clippy -p shakilla-pe`
  exit 0.
- **`crates-abi-migration`** — moved `userland/abi/` to `crates/abi/` as the
  second step of the `crates/` workspace restructure. Updated `kernel/Cargo.toml`
  path, root workspace `Cargo.toml` members, `userland/Cargo.toml` members,
  `userland/ntdll/Cargo.toml` path, `userland/kernel32/Cargo.toml` path,
  `xtask/src/lint.rs` roots, and doc references. BIOS + UEFI exit code 33;
  lint OK.
- **TASK-01 — CI BIOS/UEFI boot-test recovery** (2026-12-21, PR #1 merged into
  `main`). Root cause was runner wiring, not the guest: the native QEMU path
  never created the COM2 UART, so the guest's stdin poll read a floating bus
  (`0xFF`) and printed `STDIN_FAIL` on both firmwares. The native path now
  attaches the COM2 chardev socket like the WSL path and injects the test byte
  through it; `target/serial.log` and `target/qemu-stderr.log` are captured on
  every run. Evidence: CI run
  [50759500108](https://github.com/adhitiad/shakilla/actions/runs/50759500108)
  green on `Lint and clippy`, `Boot test (bios)` and `Boot test (uefi)`
  (`STDIN_OK`, QEMU exit code 33); re-verified locally on both firmwares at
  commit `89512f2`. Design note:
  [`processing/task-01-ci-boot-test-recovery.md`](../processing/task-01-ci-boot-test-recovery.md);
  audit resolution: A-01 in
  [`audit/2026-12-21-repository-baseline.md`](../audit/2026-12-21-repository-baseline.md).
  The task file stays under `in-progress/` so existing audit and design-note
  links keep resolving; archive it only after updating those links.
- **TASK-02 — Internal documentation integrity** (2026-12-21, PR #2 merged
  into `main`, merge commit `4c0f9ed`). Repaired stale paths (`pe/`,
  `userland/ntdll`, `userland/kernel32`, `xtask/src/qemu.rs`) across README,
  AGENTS.md, CONTRIBUTING, public docs, subsystem notes and agent skills;
  synced syscall tables with `crates/abi` (SSN `0x00..0x1C`) and marker lists
  with `REQUIRED_MARKERS`; completed the internal index; stopped ignoring
  `docs/internal/` in `.gitignore` so the planning source of truth resolves
  for fresh clones. Evidence: CI runs
  [50768397494](https://github.com/adhitiad/shakilla/actions/runs/50768397494)
  and [50768245787](https://github.com/adhitiad/shakilla/actions/runs/50768245787)
  green (lint, BIOS and UEFI boot tests); local BIOS + UEFI runs at commit
  `89512f2` (all 18 markers plus `STDIN_OK`, QEMU exit code 33);
  `cargo run -p xtask -- lint` OK (89 source files); 186 internal Markdown
  links resolve. Verification findings (dormant TLS callbacks, unverified
  `WaitForMultipleObjects`, false `CHILD_SPAWNED` claim):
  [`audit/2026-12-21-task02-documentation-verification.md`](../audit/2026-12-21-task02-documentation-verification.md).
  The task file was archived here from `in-progress/`; links in the audit
  records and the in-progress index were updated to the new location.
- **TASK-04 — PE Loader Hardening** (2026-12-22, PR #8 merged into `main`,
  merge commit `d8ceeb4`; post-merge fix `1b7d1e0`). Implemented comprehensive
  PE32/PE32+ parser validation and kernel loader hardening: threat model with
  invariants, deterministic malformed-header fixtures, overflow/overlap/directory
  tests, W^X enforcement (parse-time rejection + page-level gate), TLS callback
  end-to-end verification with `tls_fixture.exe`, 22 parser tests, lint OK (121
  files), QEMU BIOS + UEFI exit code 33 with `TLS_CALLBACK_OK` marker. Evidence:
  `docs/internal/done/TASK-04-pe-loader-hardening.md`; log files at
  `E:\opencode\tmp\task04/`.
- **TASK-11 — Release and build reproducibility** (2026-12-23, PR #14 merged
  into `main`, merge commit `482620c`). The release workflow now gates on lint,
  Clippy and release-mode BIOS + UEFI boot tests of the shipped images, records
  `MANIFEST.txt` provenance, verifies `SHA256SUMS`, publishes atomically
  through a draft release, and derives notes from the exact `CHANGELOG.md`
  section. `xtask test` gained `--release`, and the WSL QEMU path tolerates a
  missing disk image. Evidence: release run
  [51267504611](https://github.com/adhitiad/shakilla/actions/runs/51267504611)
  green on tag `v0.0.1-alpha`; PR #14 CI green at `f4053bd`; local BIOS + UEFI
  release boot tests exit code 33. Details:
  [`in-progress/TASK-11-release-and-build-reproducibility.md`](../in-progress/TASK-11-release-and-build-reproducibility.md);
  reproducibility limits: [`reproducibility.md`](../reproducibility.md).
