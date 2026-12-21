# TASK-05 — Syscall Boundary and User-Memory Safety Audit

- Priority: P1
- Status: Implemented and verified; awaiting PR review and merge
- Audit: A-05
- Depends on: none

## Objective
Prove that every syscall safely validates user pointers, lengths, handles, and output writes before accessing kernel memory or changing kernel state.

## Scope
- Inventory every syscall dispatch case and its argument contract.
- Audit null pointers, canonical/user-range limits, alignment, integer overflow, zero length, cross-page buffers, and permissions.
- Check time-of-check/time-of-use assumptions and active address-space ownership.
- Ensure failures return documented NTSTATUS values and do not partially mutate state.
- Add negative tests using invalid user buffers.

## Checklist
- [x] Build a syscall-by-syscall argument and pointer inventory. — 29-arm inventory table in the [design note](../processing/task-05-syscall-boundary-audit.md).
- [x] Verify all user reads require readable user mappings. — Every read goes through `check_range`/`user::read_wstr`; the unchecked registry buffer reads are fixed (audit T5-01) and raw `space.read_*` is no longer used for user buffers without a prior range check.
- [x] Verify all kernel-to-user writes require writable user mappings. — All output writes use `write_bytes`/`write_u64`/`write_u32` (each `check_range(write=true)`); the registry IOSB-into-wrong-slot writes are removed (T5-10).
- [x] Verify length multiplication/addition uses checked arithmetic. — `stack_arg` offsets, `read_wstr` byte count, stack-size round-up and slot addresses are checked (T5-03); 32-bit stack parameters are masked via `stack_arg_u32` (T5-13).
- [x] Test unmapped, read-only, noncanonical, overflowing, null, and cross-page pointers. — Conformance checks: `readfile_null_buffer`, `readfile_unmapped_buffer`, `readfile_kernel_address` (USER_LIMIT/canonical-hole rejection), `readfile_readonly_buffer`, `readfile_crosspage_buffer/length/content`, `valloc_size_overflow` — all in the suite, all passing.
- [x] Test invalid handles and invalid structure alignment. — Invalid-handle checks already existed (`closehandle_invalid`, `wait_single_invalid_handle`, `resumethread_invalid`, `setevent_invalid_handle`, `writefile_invalid_handle`); alignment: `readfile_unaligned_buffer` proves the byte-wise kernel copy is alignment-agnostic (the boundary imposes no struct-alignment requirement, documented).
- [x] Review copy loops and maximum transfer sizes. — `MAX_WRITE` 16 MiB with 4 KiB chunks, `MAX_ALLOCATION` 256 MiB, `MAX_KEY_LEN` 256 units, writable-FS 64 MiB/4096 files, handle/TLS/process caps — reviewed and documented in the audit.
- [x] Verify all failure paths leave locks, references, and state consistent. — `create_thread` rolls back mappings/handles (T5-04); `create_event`/`create_key`/`create_file` remove the handle on output-write failure; `create_process` validates up front and leaves a failed creation inert; `PROCESSES`/`CURRENT_PROCESS_INDEX` are MutexGuards scoped to the dispatch call.
- [x] Run lint and BIOS/UEFI QEMU tests. — `xtask lint` OK (110 files); clippy kernel/wincompat/pe/abi exit 0; BIOS and UEFI boot tests green: all required markers plus `STDIN_OK` and `CONFORM_ALL_OK` (117 TASK-03 checks + the TASK-05 boundary checks), QEMU exit 33.
- [x] Record remaining unsupported semantics in the API matrix. — `docs/public/api-reference.md`: resource caps, D8 resolved, registry IOSB/ResultLength semantics, `NtCreateThread` conflict rejection, `NtCreateProcess` inert-on-failure, `NtTerminateProcessEx` ownership; K1 stays open under TASK-06 and the `STDIN_OK` contract gap is recommended for TASK-08.

## Acceptance criteria
No syscall can dereference an unchecked user pointer. Negative tests return controlled errors and do not panic or corrupt the kernel.

**Met:** the unchecked registry reads (T5-01) were the only violation and are fixed; the negative tests return controlled NTSTATUS values (998/87/487/6 as applicable), and both firmware runs complete without panics, exception dumps or corruption.

## Verification evidence (2026-12-21)

- `cargo run -p xtask -- test` (BIOS) and `--firmware uefi` (UEFI), WSL QEMU path: all required markers including `WAIT_MULTI_OK`, `CONFORM_ALL_OK`, `STDIN_READY`, `STDIN_OK`, `USER_EXIT_OK`; QEMU exit code 33; "test passed" on both firmwares.
- `cargo run -p xtask -- lint`: OK (110 source files).
- `cargo clippy` for `shakilla-kernel`, `ntdll`, `kernel32`, `shakilla-pe`, `shakilla-abi`: exit 0.
- `llvm-readobj` relocation dump for the rebuilt `Apps/hello.exe`: `ImageBase 0x140000000`, sections `.text/.rdata/.bss/.idata/.reloc`, base-relocation table present (1 block, `BaseRelocationTableSize 0xC`).
- Findings record: [task05-syscall-boundary-audit.md](../audit/2026-12-21-task05-syscall-boundary-audit.md); design note: [task-05-syscall-boundary-audit.md](../processing/task-05-syscall-boundary-audit.md).

## Out of scope
Adding new syscalls before the existing boundary is audited.
