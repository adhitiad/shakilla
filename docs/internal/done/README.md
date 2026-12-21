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
