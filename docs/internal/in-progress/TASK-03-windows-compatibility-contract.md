# TASK-03 — Windows Compatibility Contract and Conformance Matrix

- Priority: P1
- Status: Implemented and verified; awaiting PR review and merge
- Audit: A-03, A-12
- Depends on: TASK-02 (merged via PR #2; this work is based on main at
  `791c71e`, which includes the TASK-02 close-out, because the task audits
  the matrix TASK-02 repaired)

## Objective
Define exactly which Windows binary and API behaviors Shakilla supports, and prove each “Working” entry with executable tests. Maintain a workload register that records which third-party applications have actually been inspected, loaded, executed, or conformance-tested on Shakilla.

## Scope
- Separate Implemented, Tested, Partial, Stub, Unsupported, and Planned.
- For each API, record ABI/signature, supported flags, parameter constraints, error behavior, and test evidence.
- Distinguish Shakilla's private syscall numbering from Windows NT syscall compatibility.
- Add a small representative PE test suite; do not claim broad app compatibility from one hello program.
- Maintain the [application compatibility workload register](../application-compatibility-workloads.md).
- Document unsupported DLLs and PE features.

## Checklist
- [x] Define status vocabulary and evidence requirements. — `docs/public/api-reference.md` "Status vocabulary and evidence requirements": Tested / Partial / Implemented / Stub / Unsupported / Planned, each with its evidence rule; the old `Working` label is retired and mapped.
- [x] Audit every row in `docs/public/api-reference.md` against implementation. — Every row re-derived from the code (kernel handlers, ntdll stubs, kernel32 wrappers, loader, samples); corrected rows and eight confirmed defects (F-01..F-08) recorded in the [TASK-03 compatibility audit](../audit/2026-12-21-task03-compatibility-audit.md).
- [x] Add a sample test for every API marked Tested/Working. — 117 named conformance checks in `userland/samples/conformance.{h,c,fs}` (linked into `Apps/hello.exe`; 106 at the first push, +11 in the PR review iteration) plus the `hello.c` markers; every Tested/Partial matrix row cites its marker/check names in the Evidence column. Rows that cannot be honestly tested (K1–K5) say what coverage would require instead of claiming a test.
- [x] Test success and failure paths for each API. — Success + rejection/failure paths for the virtual-memory, file (initramfs and writable), handle, thread, wait, event, TLS, console and termination surfaces; documented deviations (D4–D7) are asserted as-is so they stay pinned. Paths that would hang or end the run (blocking WMO wake, timeout-0 polling, child spawn, nonzero ExitProcess) are deliberately not asserted and are named in the defect/deviation registries.
- [x] Document unsupported DLL imports and binary formats. — `docs/public/api-reference.md` "Not implemented": unsupported DLL list, rejected PE machines/features, relocation-table facts per shipped image, and the syscall-numbering distinction (Shakilla SSNs `0x00..0x1C` vs Windows NT syscalls; SSN `0x18` unreachable).
- [x] For each proposed external PE workload, inventory imports, subsystem, runtime dependencies, and required OS facilities before attempting execution. — Satisfied as process: no external workload reached an execution attempt (GUI/shell/installer prerequisites are missing; WinRust stays a candidate import-study source per the External Reference Review). The register's promotion rules and the review's boundaries are respected and restated in the matrix.
- [x] Record binary SHA-256, upstream version/commit, target architecture, execution environment, test scenario, exit status, and captured evidence for every executed workload. — No third-party workload was executed. The in-repo fixture's verified artifacts are recorded below (SHA-256, size, build commands, environment, markers, exit codes); PE `TimeDateStamp` means rebuilds are not byte-identical, so the hashes identify the exact verified binaries (build provenance limitation tracked with TASK-11).
- [x] Distinguish Reference only, Candidate, Inspected, Loaded, Executed, Conformance-tested, and Blocked; successful mapping is not execution. — Register stages unchanged; the `Apps/hello.exe` row now carries Executed + local conformance evidence with CI still authoritative for a pushed commit; no third-party row was promoted.
- [x] Treat WinRust as an API/import study source; do not use its complete shell or installer as a compatibility gate. — Honored; the matrix's "Not implemented" section and the register both state the boundary.
- [x] Align README wording with the actual compatibility boundary. — `README.md` keeps the TASK-02 product-direction wording, syncs the marker list with `REQUIRED_MARKERS`, and documents the conformance suite; no general compatibility claim remains anywhere in the tree.
- [x] Link test artifacts or source markers from the matrix. — Matrix rows cite serial markers and `conform:<name>` check names; the Verification section names the sources, the xtask contract and the evidence locations.

## External reference
See [External Reference Review](../audit/2026-12-21-external-reference-review.md). The-Rustceeans/WinRust is a Windows desktop-shell application, not an operating system. Its source may help identify real Windows API usage, but only small, independently runnable binaries should be considered after static dependency analysis. The full shell and system-changing installer are outside this task's current test scope.

## Acceptance criteria
Every claimed working API has a repeatable test and documented constraints. Every third-party application described as running on Shakilla has evidence that the guest entered and executed that exact binary and completed a defined scenario. A compatibility claim additionally requires repeatable conformance results for its documented scope. No text implies general Windows application compatibility.

**Status of the criteria:** every `Tested` row now has a repeatable test (BIOS + UEFI, enforced by `xtask test`) and documented constraints/deviations; no third-party application is described as running on Shakilla (the register contains none at Executed or above); the conformance suite gives repeatable results for the documented in-repo scope; a tree-wide grep confirms no general compatibility claim.

## Out of scope
Implementing all Win32 APIs or using an unmodified Windows kernel syscall ABI.

## Verification evidence (2026-12-21)

Environment: Windows host, WSL Ubuntu QEMU path (no native QEMU), debug builds. Branch `task-03-windows-compatibility-contract`; verified commit `9205039` on main `791c71e` (TASK-02 merged via PR #2). The final lint/BIOS/UEFI chain below was re-run on the exact committed tree after the last whitespace-only touch-up. Full logs under `E:\opencode\tmp` (task-03-*), repo artifacts under `target/`.

- `cargo run -p xtask -- lint`: 110 source files OK, exit 0 (`task03-final-lint.log`). Lint roots repaired to scan `crates/` (F-08).
- `cargo clippy -p shakilla-kernel --target x86_64-unknown-none`, `-p shakilla-pe -p shakilla-abi`, `-p ntdll -p kernel32 --target x86_64-pc-windows-msvc`: all exit 0, no new warnings from touched code (`task03-clippy-*.log`).
- `cargo run -p xtask -- test` (BIOS) and `cargo run -p xtask -- test --firmware uefi`: all 20 `REQUIRED_MARKERS` present — including the newly required `WAIT_MULTI_OK` and `CONFORM_ALL_OK` — no failure markers, QEMU exit code 33 (`task03-final-bios.log`, `task03-final-uefi.log`, `target/serial.log`).
- Conformance suite: 117 named checks (106 at the first push + 11 from the PR review iteration R-01..R-05), all passing in both firmwares; suite design and safety analysis in the [design note](../processing/task-03-windows-compatibility-contract.md).
- PR review iteration (second push): all four Codex inline findings and the three Kilo suggestions were addressed — kernel `NtCreateFile` initramfs-namespace check + writable-handle access enforcement, `kernel32!CreateEventA/W` Win32 BOOL normalization, suite hardening (`valloc_zero_fill`, `writable_write_only_read_denied`, `create_new_initramfs_shadow*`, `create_always_initramfs_denied`, `createevent_nonzero_*`), and trailing newlines. Triage details: the audit record's "PR review iteration" section.
- Review iteration re-verification (tree of the second push): `cargo run -p xtask -- lint` 110 files OK, exit 0; clippy kernel / pe+abi / ntdll+kernel32 all exit 0; BIOS and UEFI boot tests: all 20 required markers present (`WAIT_MULTI_OK`, `CONFORM_ALL_OK` with all 117 checks), QEMU exit code 33 (`task03-iter2-{lint,clippy-*,bios,uefi}.log`); refreshed PE evidence `task03-evidence\pe-relocations-iter2.txt`; new `Apps/hello.exe` artifact 29,331 bytes, SHA-256 `6901a459f3906a7553754e1d4588f997b6d1d7469b230ceff1173d3a42381c62`.
- Branch-hygiene revert (third push): `e11b802` had swept incomplete TASK-05 work-in-progress from a concurrent session in the shared working tree (`Outcome::Frame` without its match arm → CI E0004 on the PR merge ref; unused `read_wstr`; TASK-05 status markers). With the TASK-05 session paused, the follow-up commit restored the five foreign files to their TASK-03-scoped state; the WIP is preserved in `e11b802` history plus `E:\opencode\tmp\task05-wip-uncommitted-2209.patch`. The reverted tree re-verified green end to end: lint exit 0, clippy kernel / pe+abi / ntdll+kernel32 exit 0, BIOS and UEFI all 20 markers incl. `CONFORM_ALL_OK` (117 checks), QEMU exit 33 (`task03-iter3-*.log`, PE evidence `task03-evidence\pe-relocations-iter3.txt`).
- PE binary/relocation evidence for all four images (`llvm-readobj --file-headers --sections --relocations`): `task03-evidence\pe-relocations.txt`. Verified artifact hashes (build of this tree; `TimeDateStamp` differs per rebuild):
  - `Apps/hello.exe` 28,307 bytes, SHA-256 `7dee12081c4a80a46616c58163f4a90ebefddac2165062d4c4964cebdfece672`
  - `Apps/child.exe` SHA-256 `cd57621ed9da2af4d94c587c4201e521af12c60fe402b5b96e55198901566bc7`
  - `System32/ntdll.dll` SHA-256 `6f8dda2af415e4e434ecdfc3f694eec7b9661bc826ac07d0399630ab758f1d24`
  - `System32/kernel32.dll` SHA-256 `9800dbf9b194ff8050593cac7466ae57870dd95c946a08dcdf4fe5ee19cd4350`
- Diagnostic runs proving the fixed defects: `task03-baseline-bios.log` (WAIT_MULTI_OK absent pre-fix), `task03-bios-run2.log` (`DIAG_WMO=00000013` RAX-convention proof, `CONFORM_FAIL writable_create`, `CONFORM_FAIL wait_single_timeout`, `KERNEL PANIC ... tls.rs:36`, exit 35).
- Authoritative pass state for a pushed commit: the latest CI run on branch `task-03-windows-compatibility-contract` (BIOS + UEFI boot tests, lint/clippy, PE evidence artifact).