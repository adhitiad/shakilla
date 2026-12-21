# Shakilla Repository Baseline Audit

- Date: 2026-12-21
- Repository: `adhitiad/shakilla`
- Branch inspected: `main`
- Scope: repository tree, README, architecture overview, Windows API reference, task index, selected kernel/syscall/loader/USB/xtask sources, and the latest visible GitHub Actions run.
- Nature: read-only baseline review. No local build or hardware validation was performed during this audit.

## Executive summary

Shakilla is an early x86_64 Rust operating-system prototype with a real PE32+ user-mode execution path and a deliberately small Windows NT/Win32 compatibility surface. It should not be described as a general Windows application compatibility layer yet.

The repository contains meaningful implementation areas (boot, paging, process/thread scheduling, PE loading, NT-style syscalls, user-mode DLLs, initramfs, and preliminary USB code). Presence of source files is not proof that every subsystem is initialized, exercised, or reliable.

The immediate blocker is verification: the latest inspected CI run reported successful lint/Clippy jobs but failed BIOS and UEFI boot-test jobs. Therefore the README statement that both boot tests pass is stale until reproduced and corrected.

## Findings

### A-01 — BIOS and UEFI boot tests are failing in the inspected CI run
- Severity: P0
- Confidence: confirmed from the inspected workflow run and job logs.
- Evidence: latest visible run had lint and Clippy succeed while both boot-test jobs failed. The failure path in the runner includes waiting for `STDIN_READY` and injecting test input; the log did not provide a complete guest serial trace in the inspected output.
- Impact: the repository's minimum end-to-end verification gate is not currently demonstrated. Kernel and userland changes cannot be considered verified.
- Action: isolate native-QEMU versus WSL runner behavior, preserve full serial/QEMU stderr on failure, make input injection deterministic, and require BIOS + UEFI pass before closing the task.
- Task: [TASK-01](../in-progress/TASK-01-ci-boot-test-recovery.md).
- Resolution (2026-12-21, run [50759500108](https://github.com/adhitiad/shakilla/actions/runs/50759500108), branch `task-01-ci-boot-test-recovery`): root cause was runner wiring, not the guest — the native QEMU path never created the COM2 UART, so the guest's stdin poll read a floating bus (`0xFF`) and printed `STDIN_FAIL` on both firmwares; the monitor `sendkey` injection could never reach COM2-based stdin. The native path now attaches the COM2 chardev socket like the WSL path and injects the test byte through it; `target/serial.log` and `target/qemu-stderr.log` are captured and uploaded on every run. Lint/Clippy and both boot-test jobs are green with `STDIN_OK` and QEMU exit code 33. Design note: [task-01-ci-boot-test-recovery.md](../processing/task-01-ci-boot-test-recovery.md).

### A-02 — Internal documentation references missing files
- Severity: P1
- Confidence: confirmed from the repository tree.
- Evidence: `README.md`, `AGENTS.md`, `docs/public/architecture-overview.md`, and agent rules reference `docs/internal/README.md` and/or `docs/internal/roadmap.md`; these files were absent in the inspected tree. `docs/internal/in-progress/README.md` exists.
- Impact: contributors and coding agents are directed to non-existent project guidance; roadmap and task state are fragmented.
- Action: add a canonical internal index and roadmap, repair links, and define status transitions.
- Task: [TASK-02](../done/TASK-02-internal-documentation-integrity.md) (Done — PR #2 merged, merge commit `4c0f9ed`; task file archived under `done/`).
- Resolution (2026-12-21, branch `main` at commit `89512f2` plus the TASK-02 documentation change): `docs/internal/README.md` and `docs/internal/roadmap.md` now exist and are linked from the repository root; the task lifecycle and evidence policy are defined in `docs/internal/README.md`; stale `pe/`, `userland/ntdll`, `userland/kernel32` and `xtask/src/qemu.rs` references were repaired across README, AGENTS.md, public docs, subsystem notes, agent skills and CONTRIBUTING. BIOS/UEFI verification run behind the repair and its findings: [task02-documentation-verification.md](2026-12-21-task02-documentation-verification.md).

### A-03 — Compatibility scope is narrow and must remain explicitly bounded
- Severity: P1
- Confidence: confirmed by `docs/public/api-reference.md`.
- Evidence: the matrix documents a Shakilla-specific syscall ABI, a small set of Win32/NT APIs, read-only initramfs file access, limited process creation, no registry, no GUI/networking, no standard Windows syscall-table compatibility, and no support for many common DLLs.
- Impact: ordinary Windows applications will generally fail at unresolved imports or unsupported API behavior. The phrase “Windows-compatible” needs a clear qualification.
- Action: maintain a tested compatibility matrix, build representative API conformance tests, and avoid blanket compatibility claims.
- Task: [TASK-03](../in-progress/TASK-03-windows-compatibility-contract.md).

### A-04 — PE loader needs adversarial validation before broad binary claims
- Severity: P1
- Confidence: confirmed gaps in documented feature coverage; exploitability not established.
- Evidence: the API reference lists unsupported forwarded exports, delay-load imports, bound imports, TLS directory/callbacks, load configuration, and PE machine types other than x86_64 PE32+. The loader handles untrusted executable metadata.
- Impact: malformed or unusual PE files may be rejected, misloaded, or expose memory-safety and isolation defects if validation is incomplete.
- Action: create malformed-input tests, validate every offset/size/alignment/overflow, enforce section permissions, and document unsupported directories.
- Task: [TASK-04](../in-progress/TASK-04-pe-loader-hardening.md).

### A-05 — User-memory and syscall boundary require systematic safety review
- Severity: P1
- Confidence: risk requiring code-level validation.
- Evidence: the architecture relies on user pointers, page-table translation, syscall argument decoding, and copies between user and kernel memory. Existing documentation describes range checks, but this audit did not exhaustively prove every syscall path.
- Impact: a missed pointer validation, integer overflow, or cross-page copy bug can crash or corrupt the kernel.
- Action: audit every syscall input/output pointer, length, handle, and status path; add negative tests for unmapped, read-only, overflowing, and cross-page ranges.
- Task: [TASK-05](../in-progress/TASK-05-syscall-boundary-and-user-memory-audit.md).
- Resolution (2026-12-21, branch `task-05-syscall-boundary-audit`): all 29 dispatch arms inventoried and audited. One unchecked-dereference class found and fixed (registry `UNICODE_STRING` buffer reads, T5-01), plus 32-bit stack-argument decoding (T5-13, pre-existing on `main` and silently breaking console/file I/O after deep stack usage), failure-path state leaks, unbounded per-process resources, weak VEH handler validation, and a missing handle-ownership check. Negative boundary tests added to the conformance suite; BIOS + UEFI runs green with `STDIN_OK` restored. Findings: [task05-syscall-boundary-audit.md](2026-12-21-task05-syscall-boundary-audit.md). K1 (blocking multi-object wake) remains open under TASK-06.

### A-06 — Handle, process, and thread lifecycle semantics are simplified
- Severity: P1
- Confidence: confirmed by API reference limitations.
- Evidence: process creation is documented as an MVP hardcoded to `Apps/child.exe`; waits cover limited object types; handle semantics and synchronization are partial; APCs and richer object semantics are absent.
- Impact: applications relying on normal Win32 process and synchronization contracts will not behave correctly.
- Action: define object ownership/refcounts, handle access/close semantics, wait state transitions, termination cleanup, and conformance tests before expanding API surface.
- Task: [TASK-06](../in-progress/TASK-06-process-thread-and-handle-lifecycle.md).

### A-07 — Filesystem functionality is currently read-only and incomplete
- Severity: P2
- Confidence: confirmed by API reference.
- Evidence: documented file access is limited to read-only initramfs paths; writable files, directories, pipes, memory-mapped files, and registry are listed as unimplemented.
- Impact: installers, settings, logs, caches, and many applications cannot operate.
- Action: specify a VFS boundary and persistent writable storage design before adding more file APIs; test path normalization and access control.
- Task: [TASK-07](../in-progress/TASK-07-filesystem-and-storage-foundation.md).

### A-08 — Input and QEMU test injection are not consistently documented
- Severity: P1
- Confidence: confirmed documentation inconsistency.
- Evidence: architecture overview says stdin/QEMU key injection is still being debugged and is not covered by a passing end-to-end test; the API reference describes stdin as working through COM2; the runner has separate native monitor and WSL socket injection paths.
- Impact: test coverage and user-visible input claims can disagree; host-specific test failures may be misdiagnosed as kernel defects.
- Action: choose one explicit test contract, test native and WSL paths independently, and align docs with actual passing evidence.
- Task: [TASK-08](../in-progress/TASK-08-input-and-qemu-test-determinism.md).

### A-09 — USB code is present, but operational support is not established
- Severity: P2
- Confidence: risk; initialization and device coverage were not proven by the inspected boot path.
- Evidence: USB UHCI, HID, and UVC source files exist, but the inspected architecture/boot description does not establish end-to-end device enumeration and driver operation.
- Impact: source presence can be mistaken for functional USB keyboard/camera support.
- Action: document supported controllers/classes and add QEMU device enumeration, descriptor, transfer, and failure-path tests before making support claims.
- Task: [TASK-09](../in-progress/TASK-09-usb-driver-validation.md).

### A-10 — Memory-management invariants need stress and fault-injection coverage
- Severity: P1
- Confidence: risk requiring deeper runtime testing.
- Evidence: the architecture describes a bitmap frame allocator, direct map, 4-level paging, address-space cloning, and user mapping APIs. The audit did not run allocator/page-table stress tests.
- Impact: leaks, double frees, stale mappings, permission errors, or address-space teardown defects can destabilize the kernel.
- Action: add allocator invariants, mapping/unmapping tests, permission tests, exhaustion tests, and process teardown stress cases.
- Task: [TASK-10](../in-progress/TASK-10-memory-management-invariants.md).

### A-11 — Release and reproducibility evidence are insufficiently established
- Severity: P2
- Confidence: confirmed that no release was visible during the inspection; further release-security status is unknown.
- Evidence: the inspected repository had no visible GitHub release/tag result in the checked response; CI boot tests were failing.
- Impact: users cannot reliably identify a tested artifact or reproduce its provenance.
- Action: define version policy, artifact naming, checksums, build metadata, and release gates only after CI is green.
- Task: [TASK-11](../in-progress/TASK-11-release-and-build-reproducibility.md).

### A-12 — Project health reporting needs a single evidence-based status source
- Severity: P2
- Confidence: confirmed documentation drift and inconsistent subsystem descriptions.
- Evidence: README, architecture overview, API reference, and task index report different levels of detail; some references are stale or missing.
- Impact: contributors cannot reliably tell implemented, tested, partial, planned, and broken features apart.
- Action: define status vocabulary and require evidence links for every “working” claim; keep public and internal docs synchronized.
- Task: [TASK-12](../in-progress/TASK-12-project-status-and-evidence-dashboard.md).
- Partial progress (2026-12-21, TASK-02): the documentation drift listed here was repaired and `docs/public/api-reference.md` now distinguishes Working / Partial / "Implemented (untested)" with the verification contract stated explicitly. The full evidence dashboard and per-row conformance audit remain [TASK-12](../in-progress/TASK-12-project-status-and-evidence-dashboard.md) and [TASK-03](../in-progress/TASK-03-windows-compatibility-contract.md).

## Recommended execution order

1. TASK-01 — restore trustworthy BIOS/UEFI verification.
2. TASK-02 — repair internal documentation and task navigation.
3. TASK-08 — stabilize and document input/test injection (coordinate with TASK-01).
4. TASK-05 and TASK-04 — harden the kernel/user and PE trust boundaries.
5. TASK-10 and TASK-06 — validate memory and process/object lifecycles.
6. TASK-03 and TASK-07 — expand compatibility and storage only behind explicit contracts.
7. TASK-09 — validate USB behavior.
8. TASK-11 and TASK-12 — release and status evidence.

Tasks are proposals, not proof that the listed defects are already fixed. Close each task only with the evidence specified in that task.
