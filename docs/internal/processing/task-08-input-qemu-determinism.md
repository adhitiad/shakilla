# TASK-08 Design Note — Input and QEMU Test Determinism

- Task: [TASK-08](../in-progress/TASK-08-input-and-qemu-test-determinism.md)
- Audit: A-08
- Branch: `task-08-input-and-qemu-test-determinism`
- Commit: `115468b` ("TASK-08: deterministic stdin and QEMU test input")
- Status: implemented and verified (BIOS + UEFI, exit code 33 both)

## Problem

A-08 requires keyboard/stdin behavior and automated input tests to be consistent
across native QEMU and WSL-based QEMU. Two defects made the stdin test
non-deterministic:

1. Kernel `read_stdin` (COM2, `0x2F8`) waited with `hlt()` forever when the
   test injector never delivered a byte. The run only ended when the global
   QEMU timeout killed the machine — an uncontrolled, non-reproducible failure
   with no `STDIN_FAIL` diagnostic.
2. The COM2 chardev socket port was hard-coded to `45458`, so parallel runs or
   hosts with a port conflict collided. The WSL injector also used a fixed
   `sleep 2` before injecting, which races against QEMU startup.

## Design

### 1. Bounded stdin read (kernel)

`kernel/src/syscalls/io.rs`: `read_stdin` now bounds its wait using
`interrupts::TICKS` (PIT 100 Hz, `STDIN_READ_TIMEOUT_TICKS = 1000` ≈ 10 s).
On timeout it prints `[stdin] read timeout …` and returns
`STATUS_IO_ERROR`, so the guest prints the detectable `STDIN_FAIL` marker
instead of hanging. Every wait is bounded; no unbounded `hlt()` loop remains.

### 2. Configurable socket port (xtask)

`xtask/src/qemu/stdin.rs`: port default `45458`, overridable via
`SHAKILLA_STDIN_PORT`; new `stdin_port()` and `chardev_arg(port)`.
`native.rs` and `wsl.rs` pass the resolved port to both `run_*_capture` and
`run_interactive`. The fixed `sleep 2` in the WSL script is removed; the
injector's bounded connect retries wait for QEMU readiness. QEMU is killed on
deadline in both paths, releasing the socket port.

## API ↔ architecture mapping (tahap 2 Rule 08)

| API / path | Kernel primitive that implements it | User-to-kernel transfer |
|---|---|---|
| `NtReadFile` on `HANDLE_STDIN` (`0x100`) | `syscalls/io.rs::read_stdin` polls COM2 LSR/RDR, copies bytes into user buffer, fills `IO_STATUS_BLOCK` | Bounded copy via `user::write_bytes` + `user::check_range` (TASK-05 validation); length masked to 32 bits; ≤16 MiB cap |
| `NtReadFile` on file handles | `syscalls/io.rs::read_file` reads initramfs / writable in-memory / volume backing | Same bounded validation + copy |
| `NtWriteFile` on console handles | `syscalls/io.rs::write_file` copies user buffer in 4 KiB chunks to COM1 | Bounded chunked copy, ≤16 MiB |
| QEMU exit (success 33 / failure 35) | `kernel/qemu.rs::exit_qemu` writes `isa-debug-exit` port `0xF4` | Direct port I/O, no user memory |
| COM2 chardev socket (test stdin injection) | Host-side xtask injector → QEMU `-chardev socket` → guest COM2 UART | No kernel involvement; guest polls port `0x2F8` |

Zero-copy/bounded check: all user pointers/lengths pass `user::check_range`
before any kernel read/write; `Length` is masked to 32 bits (TASK-05 finding).
No excessive duplication: stdin bytes are copied once into a kernel buffer
then written once to user memory.

## Binary and relocation inspection (tahap 4 Rule 08)

`llvm-readobj --file-header --section-headers --coff-imports --coff-basereloc --coff-exports`
run on every touched/shipped PE image. Evidence saved to
`E:\opencode\tmp\opencode\pe-dump/{ntdll,kernel32,hello,child,tls_fixture}.txt`.

| Image | DOS `MZ` | PE32+ (`0x20B`) | Sections | Import table | Base-reloc (Data Dir 6) | Note |
|---|---|---|---|---|---|---|
| `ntdll.dll` | yes | yes (base `0x180000000`) | 3 (`.text`, `.rdata`, `.debug`) | `RVA 0x0` (none — syscall layer) | `RVA 0x0` | loads at preferred base, no relocation table |
| `kernel32.dll` | yes | yes (base `0x180200000`) | 3 | `RVA 0x41D4` size `0x28`, IAT `0x3000` | `RVA 0x0` | loads at preferred base, no relocation table |
| `hello.exe` | yes | yes (base `0x140000000`) | 5 | `RVA 0xA000` size `0x540`, IAT `0xA148` | `RVA 0xB000` size `0xC` | one-block relocation table |
| `child.exe` | yes | yes (base `0x150000000`) | 4 | `RVA 0x4000` size `0x194`, IAT `0x4078` | `RVA 0x0` | loads at preferred base, no relocation table |
| `tls_fixture.exe` | yes | yes (base `0x180000000`, collides ntdll) | 3 | `RVA 0x20D0` size `0x14` | `RVA 0x20F8` size `0xA` | TLS dir `0x2070`; relocation applied on fallback base search |

All images carry DOS `MZ`, NT `PE\0\0` (COFF-x86-64), section table, and either
a valid base-relocation table or an explicit "loads at preferred base, no
relocation table" condition — satisfying stage 4.

## Verification evidence (tahap 5 Rule 08)

- `cargo run -p xtask -- lint`: OK (129 source files)
- `cargo check -p shakilla-kernel --target x86_64-unknown-none`: compiles (only pre-existing warnings)
- `cargo check -p xtask`: compiles clean
- `cargo deny check`: `advisories ok, bans ok, licenses ok, sources ok` (only a duplicate `windows-sys` lock-entry warning, not a blocker)
- QEMU boot test — **BIOS**: exit code 33; serial contains `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK` + all `REQUIRED_MARKERS`; no `FAILURE_MARKERS`
- QEMU boot test — **UEFI**: exit code 33; serial contains `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK`; no `FAILURE_MARKERS`
- Determinism: repeated runs on both firmwares produce identical markers; no flakiness observed. Injector connects to `127.0.0.1:45458` (or `SHAKILLA_STDIN_PORT`), waits bounded for `STDIN_READY`, sends `h\n`, waits for `STDIN_OK`.

## Remaining gate items (cannot be self-satisfied)

- Tahap 3 (guardrail review): needs a lead reviewer to verify `#![no_std]`,
  documented `unsafe`, and absence of unhandled `unwrap()`/`expect()`/panic.
- Tahap 6-bagian CLA: every PR author needs a verified CLA record (project
  CLA records; currently a draft, not yet activated per Rule 09/10).
