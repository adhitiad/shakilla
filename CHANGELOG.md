# Changelog

All notable changes to this project are documented here. The format follows
Keep a Changelog. Shakilla uses Semantic Versioning with an optional pre-release
tag (`alpha`, `beta`, `rc`, or none); the full naming convention is defined in
[docs/internal/versioning.md](docs/internal/versioning.md). In-development work
stays under `[Unreleased]`; each released version gets a `## [vX.Y.Z[-tag]] -
YYYY-MM-DD` heading that matches its git tag exactly.

## [v0.0.1-alpha] - 2026-12-23

### Added

- First prerelease of Shakilla: an x86_64 OS with its own kernel and a
  Windows-compatible userland (`ntdll.dll` as the syscall layer, `kernel32.dll`
  Win32 wrappers, real PE32+ loading). BIOS and UEFI boot are verified in QEMU
  on this tag (exit code 33, all required serial markers).
- Release bundle: BIOS and UEFI disk images, `ntdll.dll`, `kernel32.dll`,
  `hello.exe`, `child.exe`, the initramfs, both serial logs, `MANIFEST.txt`
  provenance, `SHA256SUMS` and third-party notices.

### Notes

- This prerelease is not bit-for-bit reproducible; see
  [docs/internal/reproducibility.md](docs/internal/reproducibility.md).
- Windows API coverage, deviations and known defects:
  [docs/public/api-reference.md](docs/public/api-reference.md).

## [Unreleased]

### Changed

- Socket syscalls (`NtCreateSocket..NtCloseSocket`, SSN `0x1F..0x25`) now use
  NT-style contracts: NTSTATUS return, process-owned socket handles, and out
  pointers for created handle/byte counts; docs synced.

### Added

- TASK-14 Phase A virtual-memory areas (VMA) and allocator semantics:
  - `kernel/src/memory/vm/` with sorted non-overlapping `VmArea` records
    (reservation identity, `Reserved`/`Committed` state, protection, kind),
    reserve/commit/decommit/release/protect operations with atomic rollback,
    and base-0 search that consults the VMA list as well as the page tables.
  - `ProcessState.vm: VmList` replaces the old allocation record list;
    images, stacks, guards, TEB/PEB and thread regions are registered as fixed
    areas the allocator cannot modify.
  - `NtAllocateVirtualMemory` supports reserve-only and partial commit;
    `NtFreeVirtualMemory` supports `MEM_DECOMMIT` while keeping the
    reservation. `MEM_RELEASE` still removes the whole reservation.
  - Reserved 64 KiB guard region below every user stack plus `StackBounds`
    classification and bounded-growth policy.
  - Kernel self-test coverage in `memory::selftest::vm` and userland
    `VM_REGION_OK` conformance checks (new required marker).
  - TASK-14 Phase B demand-zero faults: private anonymous `MEM_COMMIT`
    records not-present markers with the requested protection; the #PF
    handler materializes zeroed pages only for compatible user not-present
    faults and never masks protection, reserved-bit or kernel faults; syscall
    buffers are prefaulted; structured `[pf]` diagnostics and the new
    `DEMAND_ZERO_OK` marker.
  - TASK-14 Phase C allocator evidence and policy: boot-time `[bench]`
    micro-benchmarks (frame alloc/free/exhaustion, contiguous reservation,
    heap size classes and heap fragmentation), usable RAM bank enumeration
    from the firmware memory map, a DMA32 frame limit (`alloc_frame_below`)
    for UHCI, and a documented decision to keep the bitmap allocator and the
    fixed 32 MiB heap with explicit capacity policy and revisit triggers.
  - TASK-14 Phase D memory accounting: `VmStats` reserved/committed/resident/
    private/fixed per process, `[vm]` snapshots at boot, exit and reap, with
    pinned/reclaimable tracking explicitly deferred to the DMA-ownership and
    page-cache tasks.
  - TASK-14 Phase E W^X, ownership and TLB contract: `PAGE_EXECUTE_READWRITE`
    rejected for user mappings, empty intermediate page tables reclaimed on
    unmap, centralized local `invlpg` policy, and a documented multi-core
    shootdown contract for TASK-13 (SMP page-table mutation stays disabled).
  - TASK-14 Phase F stress and evidence: model-based differential VMA test
    (200 deterministic rounds), allocation-failure pressure checks under frame
    exhaustion, reclamation latency benchmark, and recorded final latency,
    fragmentation, resident-memory and reclamation measurements.
- TASK-10 memory-management invariants and stress tests:
  - frame allocator `usable` bitmap, `FreeError` (`Unaligned`, `OutOfRange`,
    `Reserved`, `DoubleFree`) rejection/counters, `FrameStats`/`stats()`,
    validated `reserve_contiguous` boundaries, and heap `HeapStats`/`stats()`.
  - paging hardening: `USER_LIMIT` checks, `PAGE_HUGE` stripping on leaf flags,
    `walk_user_leaf` refusing supervisor/huge intermediate entries, shared
    kernel-map guards on `protect_page`/`unmap_page`, and `map_page` rollback of
    created intermediate tables (plus leaf rollback in `map_new_page`).
  - teardown hardening: clear PML4 slots before freeing children, clear all
    root entries before freeing the root, never modify shared kernel tables.
  - boot-time `memory::selftest` (`MEM_SELFTEST_OK` / `MEM_SELFTEST_FAIL`) and
    `[mem]` snapshots at `boot`, `after_selftest` and `exit` with frame and
    heap counters; new required marker `MEM_SELFTEST_OK`.
  - `userland/samples/conformance_mem.c` (`MEM_STRESS_OK` /
    `MEM_STRESS_FAIL`, required marker `MEM_STRESS_OK`): VirtualAlloc/Free
    churn, small-stack thread create/wait/close cycles and child process
    create/wait/close cycles with live parent allocations.
  - TASK-14 baseline recorded: fixed 64 GiB bitmap pair (4 MiB BSS), fixed
    32 MiB heap, no VMAs/demand paging/COW/swap/huge pages, fatal kernel page
    faults, no intermediate-table reclamation on unmap, no per-process memory
    accounting.
- TASK-05 syscall boundary conformance checks: invalid user-buffer tests
  (`readfile_null_buffer`, `readfile_unmapped_buffer`,
  `readfile_readonly_buffer`, `writefile_unmapped_buffer`,
  `writefile_writable_unmapped_buffer` → Win32 error 998), positive
  cross-page/unaligned buffer reads, and `valloc_unaligned_base`/
  `valloc_occupied_base` (errors 87/487) in the conformance suite.
- TASK-06 process, thread and handle lifecycle:
  - generation-tagged handle tables (`win/handles.rs`): a 16-bit slot
    generation in the high bits makes closed and stale handles permanently
    invalid and reused slots return a different value; close-during-wait wakes
    same-process waiters with `STATUS_INVALID_HANDLE` (deviation D10; no object
    reference counting, D11).
  - stable PID/TID wait targets and system-wide `sched::wake::wake_waiters`
    covering single- and multi-object waits, mixed event/thread/process sets
    and parent-owned child handles (K1 generalized, K3 completed);
    `NtWaitForMultipleObjects` accepts process handles.
  - validated image-path contract for `NtCreateProcess`
    (`syscalls/image.rs`: UTF-16, optional `\??\`/`\\?\` and drive prefixes,
    `SHAKILLA/`, ASCII `.exe`, no traversal components, existing initramfs
    entry); NULL selects `Apps/child.exe`.
  - parent-owned child process and main-thread handles in `NtCreateProcess`,
    suspended-child resume via `NtResumeThread`/`ResumeThread`, cross-process
    termination via `NtTerminateProcessEx`/`TerminateProcess`, rollback of
    address spaces and handles on creation failure.
  - zombie process reclamation (`syscalls/reap.rs`, `memory/teardown.rs`):
    exited non-current processes release their address space, stacks, TEBs,
    modules, allocations and handles after the CR3 switch; the table entry is
    dropped once no handle or blocked wait still names its PID.
  - `conformance_proc.c` lifecycle checks (`LIFECYCLE_OK`, required marker):
    handle generations/stale/reuse, image paths, spawn/terminate, suspended
    resume, multi-object process waits, close-during-wait and 65
    spawn/wait/close cycles. New documented deviations D10 and D11.
  - Post-review hardening (committed with TASK-06): `win/handles.rs::decode`
    rejects handle values with any bit 32..63 set as invalid aliases;
    `syscalls/threads.rs` rolls back partial stack/TEB mappings on failure,
    rejects TID overflow before mapping, allocates whole 1 MiB stack slots
    (up to 16 MiB), writes the actual `pid` into the TEB and installs the
    handle before user-visible writes with rollback; `memory/paging.rs` frees
    an allocated frame when `map_page` fails and refuses to walk shared
    supervisor/huge intermediate entries; `memory/teardown.rs::destroy_space`
    frees all private `PAGE_USER` PML4 slots 0..511 (not just slot 0);
    `syscalls/process.rs` counts blocked threads with a deadline as runnable
    during termination; `sched/wake.rs` resolves missing process/thread
    targets to `TargetState::Invalid`; `kernel32!CreateProcessA` rejects ANSI
    paths longer than 259 chars with `ERROR_FILENAME_EXCED_RANGE` (206);
    `child.c` verifies main PID >= 2, TID 1 and a worker TID 2 seeing the same
    PID on a 2 MiB stack.
- TASK-04 PE loader hardening (closes K4):
  - Threat model and invariant list
    (`docs/internal/processing/task-04-pe-loader-threat-model.md`): threats
    T1–T16, invariants I1–I10, error taxonomy and the supported-feature
    matrix.
  - Parser hardening (`crates/pe`): optional-header/data-directory area
    consistency, section raw-data ranges validated against the file and
    virtual spans against `SizeOfImage`, section-overlap detection
    (`validate_section_overlaps`), new `PeError` variants
    (`InvalidOptionalHeader`, `SectionDataOutOfBounds`,
    `OverlappingSections`); 22 host-side tests (byte-built PE32+/PE32
    fixtures, every-proper-prefix truncation loop, deterministic
    byte-corruption sweep, targeted rejections).
  - Kernel loader policy: W^X enforcement (RWX sections rejected at parse
    time plus a page-level gate in `loader/map.rs` that fails the load when
    any page ends up writable+executable) and rejection of images carrying
    non-empty load-configuration (10), bound-import (11), delay-import (13)
    or .NET CLI-header (14) directories.
  - TLS-callback verification: `Apps/tls_fixture.exe` — a hand-built PE with
    two TLS callbacks, generated per build by `xtask/src/tls_fixture/` and
    self-validated with `shakilla-pe` before packing; `NtCreateProcess` now
    runs the child's TLS callbacks (`DLL_PROCESS_ATTACH`) like the boot path;
    ntdll exports `RtlTlsStartThunk` because `SYSRET` clobbers RCX. New
    required marker `TLS_CALLBACK_OK`; failure markers `TLS_CALLBACK_FAIL`,
    `TLS_CALLBACK_BAD_ORDER`, `TLS_CALLBACK_LEA_BAD`,
    `TLS_CALLBACK_LEA_TRUNC`.
  - The fixture's preferred base deliberately collides with `ntdll.dll`, so
    every test run exercises the loader's fallback search window and DIR64
    base-relocation application (`apply_relocations` previously had no
    runtime coverage).
- TASK-03 Windows-compatibility conformance suite:
  `userland/samples/conformance.h`, `conformance.c` and `conformance_fs.c`
  are linked into `Apps/hello.exe` and assert the documented success and
  failure paths of every `Tested` row in `docs/public/api-reference.md` in
  one boot. New serial markers: `CONFORM_ALL_OK` (required) and
  `CONFORM_FAIL <name>` (failure marker). `WAIT_MULTI_OK` is now required
  too.
- Status vocabulary and evidence requirements in
  `docs/public/api-reference.md`: `Tested` / `Partial` / `Implemented` /
  `Stub` / `Unsupported` / `Planned`, replacing the old `Working` label;
  every Tested row cites its serial marker or conformance check name.
- Documented deviation registry (D1–D9) and known-defect registry (K1–K5)
  in the compatibility matrix, each with its owning task.
- Milestone 0: boots in QEMU (BIOS + UEFI) and runs a real PE32+ `hello.exe`
  through `kernel32.dll` → `ntdll.dll` → kernel syscalls.
- Cooperative/syscall-bound scheduler with user threads, `CreateThread`,
  `ExitThread`, `WaitForSingleObject`, `SwitchToThread` and blocking `Sleep`.
- Read-only initramfs filesystem: `NtCreateFile`, `NtReadFile`,
  `NtQueryInformationFile`, `CreateFileA`, `ReadFile`, `GetFileSizeEx`,
  `CloseHandle`.
- Synchronization events: `NtCreateEvent`, `NtSetEvent`, `NtResetEvent`,
  `CreateEventA/W`, `SetEvent`, `ResetEvent`.
- Thread lifecycle: `ResumeThread` and `WaitForMultipleObjects`, including
  `CREATE_SUSPENDED` thread creation and multi-handle waits.
- Process creation: `NtCreateProcess` and `kernel32!CreateProcessA`; multiple
  processes with separate address spaces; `NtTerminateProcessEx` for
  cross-process termination; process/thread lifecycle verified by the TASK-06
  `conformance_proc.c` checks (`LIFECYCLE_OK`, `CHILD_OK`).
- Vectored exception handling: `NtAddVectoredExceptionHandler`,
  `NtRemoveVectoredExceptionHandler`, `NtExceptionComplete`; VEH dispatch on
  user-mode exceptions via trampoline page.
- Basic per-thread TLS: `NtTls`, `TlsAlloc`, `TlsFree`, `TlsSetValue`,
  `TlsGetValue`.
- Allocation-free PE/COFF parser crate `shakilla-pe` used by the kernel loader.
- Agent rules, skills and the Five Coder Review / PR merge gate workflow.
- Public/internal documentation split with ADR, subsystem, debugging and
  release-checklist notes.
- TASK-12 status and evidence dashboard: `docs/internal/status.md` is now the
  subsystem-level status source (vocabulary, evidence links, last verified
  commit, review cadence), synchronized from the README, architecture
  overview, API matrix and roadmap. The application workload register records
  a filled evidence record for the in-repo `hello.exe` fixture.

### Changed

- TASK-05 syscall-boundary hardening and documentation sync: per-process
  resource caps (16384 handles, 256 TLS slots, 64 processes), VEH handler
  addresses restricted to loaded module images with a re-entrancy guard,
  `NtCreateProcess` output pointers validated up front and failed creations
  left inert, `NtTerminateProcessEx` requires the handle in the caller's
  table, registry syscalls validate `UNICODE_STRING` buffers and no longer
  write an IOSB into wrong argument slots, and `NtCreateThread` rejects
  overlapping stack/TEB ranges with rollback on every failure path. Findings
  recorded in
  `docs/internal/audit/2026-12-21-task05-syscall-boundary-audit.md`.
- TASK-03 compatibility contract: `docs/public/api-reference.md` re-audited
  row-by-row against the implementation (syscall handlers, `ntdll` stubs,
  `kernel32` wrappers, PE loader, test samples); stale rows corrected
  (console handles include `0x100`; `NtWriteFile`/`NtReadFile`/
  `NtCreateFile`/`NtQueryInformationFile` cover writable in-memory files;
  `NtWaitForSingleObject` waits on events too; the fallback image-base window
  is 1..3 GiB). `xtask lint` now scans `crates/` and guards
  `crates/wincompat` (the roots still pointed at the pre-migration `pe/` and
  `userland/ntdll` paths). Findings recorded in
  `docs/internal/audit/2026-12-21-task03-compatibility-audit.md`.
- TASK-02 documentation integrity: layout tables, syscall tables, marker
  lists, paths and verification statuses synced with the current tree
  (`crates/abi`, `crates/pe`, `crates/wincompat`, `xtask/src/qemu/`); APIs
  without automated coverage are now marked "implemented (untested)" instead
  of "Working". Findings recorded in
  `docs/internal/audit/2026-12-21-task02-documentation-verification.md`.
- TASK-11 release gating and provenance: `xtask test` gained `--release` so the
  release workflow boots the exact images it ships; the workflow now also
  gates on Clippy, records `MANIFEST.txt` (commit, toolchain, targets,
  `Cargo.lock` hash, QEMU/OVMF, build parameters), verifies `SHA256SUMS`,
  publishes atomically through a draft release, derives notes from the
  matching `CHANGELOG.md` section, and writes a deterministic tar header.
  Reproducibility limits are documented in
  `docs/internal/reproducibility.md`; no bit-for-bit claim is made.

### Fixed

- Release provenance gaps found in review: the release workflow boot-tested a
  release build and then rebuilt the images before staging, so the shipped
  files were not guaranteed to be the booted ones (PE timestamps differ per
  build). `xtask test` gained `--no-build`; the workflow now builds once and
  boots those exact files. `MANIFEST.txt` also records the MinGW `gcc` and
  `dlltool` versions, and `reproducibility.md` no longer claims a
  `-D warnings` Clippy gate that the workflow does not run.
- TASK-04 `loader/tls.rs` return-address chain: the old
  `[EntryPoint, Callback_N..Callback_1]` layout made the first callback's
  `RET` land on the entry point and skip callbacks 2..N — the chain only
  worked for single-callback images. The stack now holds the remaining
  callbacks in order followed by the entry point. Found while verifying K4
  with the two-callback fixture; the fixture's `lea r9` REX.W encoding bug
  (32-bit `lea r9d` truncating the RIP-relative EA) was found and fixed the
  same way — the relocation-coverage change is what exposed it.
- TASK-05 32-bit stack-argument decoding: `stack_arg` read full 64-bit slots
  for parameters the stub signatures declare as `ULONG`/`DWORD`
  (`NtWriteFile`/`NtReadFile` `Length`, registry lengths). The x64 convention
  leaves the upper half of a narrower argument undefined, so once the stack
  padding held stale non-zero garbage (the conformance suite's deeper stack
  usage), legitimate lengths were read as e.g. `0x1_0000_0013` and rejected
  with `STATUS_INVALID_PARAMETER` — silently breaking every `WriteFile`/
  `ReadFile` after the suite, including the stdin scenario (`STDIN_OK`
  vanished while CI stayed green because `STDIN_OK` is not a required
  marker). All 32-bit stack parameters now go through `stack_arg_u32`.
  Pre-existing on `main`; diagnosed with temporary kernel diagnostics
  (TASK-05 audit finding T5-13).
- TASK-03 syscall return-value contract: the dispatch epilogue wrote the
  NTSTATUS into the thread's *saved* frame instead of the live syscall
  frame, so every immediate syscall returned its SSN as the user-visible
  "status" (e.g. `WaitForMultipleObjects` returned `0x13`). Because all SSNs
  are small positive numbers, `kernel32`'s `status >= 0` checks reported
  false success and no failure path was observable. The epilogue now writes
  `frame.rax` (mirrored into the saved frame), restoring the documented
  "RAX = SSN in / NTSTATUS out" contract. This is also the true root cause
  of the missing `WAIT_MULTI_OK` marker recorded as TASK-02 audit V-02.
- TASK-03 `kernel32` wait wrappers: `STATUS_TIMEOUT` (success severity,
  `0x102`) was matched after the `>= 0` arm in `WaitForSingleObject` and
  `WaitForMultipleObjects`, so every timed-out wait reported
  `WAIT_OBJECT_0`. The timeout arm now matches first.
- TASK-03 `NtCreateFile` writable files: the syscall passed the
  initramfs-mapped name (prefix already stripped) to
  `WritableFs::create_or_open`, which expects a full Windows path and
  strips the prefix again — every create disposition failed with
  `STATUS_OBJECT_NAME_NOT_FOUND`. It now passes the full path; the
  writable in-memory filesystem is exercised end-to-end through Win32.
- TASK-03 `NtTls` kernel panic: `TLS_FREE` indexed every thread's TLS
  vector unconditionally; threads created after a slot allocation carry
  shorter vectors, so `TlsFree` from user mode panicked the kernel
  ("index out of bounds"). The loop is now length-guarded and new threads
  are sized to the current slot count so TLS set/get work on them.
- TASK-03 `NtQueryDirectoryFile`: enumeration truncated each name by 8
  characters (`names()` keys are already relative to the `C:\Shakilla\`
  root). Names are returned verbatim now.
- TASK-03 `NtCreateThread`: a NULL `ThreadId` pointer (allowed by Win32 and
  forwarded by the `kernel32` wrapper) was rejected with
  `STATUS_ACCESS_VIOLATION` because page 0 is never mapped; NULL is now
  accepted as "no output requested".
- TASK-03 `kernel32!GetCommandLineW`: stale comment claimed the
  `CommandLine.Buffer` offset `0x70`; the code correctly reads `+0x78`
  (UNICODE_STRING header at `+0x70`, `.Buffer` at `+0x08`).
- TASK-03 PR review iteration (after the first push): `NtCreateFile` create
  dispositions no longer shadow read-only initramfs names (`CREATE_NEW`
  collides, other dispositions are denied); writable handles now enforce the
  requested access (`readable`/`writable` reflect `GENERIC_READ`/
  `GENERIC_WRITE`); `kernel32!CreateEventA/W` normalize Win32 `BOOL`
  arguments (nonzero = TRUE) while the kernel keeps strict 0/1 validation;
  the conformance suite grew from 106 to 117 checks (zeroed-page assertion,
  write-only read denial, initramfs shadow checks, BOOL normalization
  checks) and the three conformance sources gained trailing newlines.
- CI boot tests: the native QEMU path never created the COM2 UART, so the
  guest's stdin poll read a floating bus (`0xFF`) and every BIOS/UEFI job
  failed with `STDIN_FAIL`. The native path now attaches the COM2 chardev
  socket exactly like the WSL path and injects the test byte through it;
  failures keep `target/serial.log` and `target/qemu-stderr.log` artifacts
  and append the QEMU stderr tail to the error message.

### Notes

- Shakilla uses its own syscall numbers (`0x00..0x1C`); unmodified Windows
  `ntdll.dll` binaries are not a target yet.
- Console input: `NtReadFile` on stdin via COM2 serial input, covered
  end-to-end in QEMU (BIOS + UEFI) by the automated test with the `STDIN_OK`
  marker; the PS/2 keyboard path is implemented but not used by the test
  contract.
