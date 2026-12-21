# TASK-02 Documentation Verification Findings

- Date: 2026-12-21
- Repository: `adhitiad/shakilla`
- Branch inspected: `main` at commit `89512f2` (documentation-only edits made
  on top of this tree; no kernel/ABI/userland code changed)
- Verification runs: local `cargo run -p xtask -- test` (BIOS) and
  `cargo run -p xtask -- test --firmware uefi` (UEFI), WSL Ubuntu QEMU path
  (no native QEMU on the host). Both runs: all 18 `REQUIRED_MARKERS` present,
  `STDIN_OK` observed, QEMU exit code 33. Full xtask output captured under
  `E:\opencode\tmp\task02-bios-test.log` and `task02-uefi-test.log`.
- Task: [TASK-02](../done/TASK-02-internal-documentation-integrity.md) (Done — PR #2 merged, merge commit `4c0f9ed`)

## Findings

### V-01 — TLS-callback path is implemented but dormant (confirmed)
- Evidence: `kernel/src/loader/tls.rs` chains TLS callbacks before the entry
  point and `process.rs` invokes it, but `llvm-readobj --file-headers` on
  `target/userland/samples/hello.exe` shows `TLSTableRVA: 0x0`,
  `TLSTableSize: 0x0` — the MinGW `-nostdlib` build emits no PE TLS directory
  from the `.CRT$XLB` registration in `hello.c`. `TLS_CALLBACK_OK` never
  appears in either serial log.
- Impact: documentation must not present TLS-callback support as verified;
  the `hello.c` comment claiming it verifies TLS-directory processing is
  misleading.
- Action taken: public and internal docs now mark the path "implemented,
  unverified". Real coverage requires a test image that actually carries a
  TLS directory; tracked with the PE loader conformance work
  ([TASK-04](../in-progress/TASK-04-pe-loader-hardening.md)).

### V-02 — `WaitForMultipleObjects` does not succeed in the test sample (confirmed by absence)
- Evidence: `hello.c` creates two manual-reset events, signals both, then
  calls `WaitForMultipleObjects(2, handles, TRUE, INFINITE)` and prints
  `WAIT_MULTI_OK` only on `WAIT_OBJECT_0`. The marker appears in neither the
  BIOS nor the UEFI serial log, and no failure marker fires (the sample prints
  nothing on other results). The kernel handler (`NtWaitForMultipleObjects`,
  SSN `0x13`) and the `kernel32` wrapper exist.
- Impact: previous documentation claimed the API was "exercised by the QEMU
  test sample"; the evidence contradicts this. There is likely a real defect
  in the wait path or wrapper argument handling.
- Action taken: `docs/public/api-reference.md` and
  `docs/internal/subsystems/scheduler.md` now mark the API
  "implemented (untested)" with the observed behavior. A failing regression
  test and the fix belong to the wait/handle lifecycle task
  ([TASK-06](../in-progress/TASK-06-process-thread-and-handle-lifecycle.md)).
- Update (TASK-03, 2026-12-21): root cause confirmed — the hypothesis above
  was wrong for the already-signaled case. The syscall dispatch epilogue
  wrote the NTSTATUS into the thread's saved frame instead of the live
  frame, so user mode received the SSN (`0x13`) as the "status"; the wait
  path and wrapper arguments were correct. Fixed in
  [F-01 of the TASK-03 compatibility audit](2026-12-21-task03-compatibility-audit.md);
  `WAIT_MULTI_OK` now appears in both firmwares and is a required marker.
  The remaining defect is the *blocking* multi-object wake path
  (`wake_handle` ignores multi-object waits), recorded as matrix K1 and
  still owned by TASK-06.

### V-03 — Child-process path is dormant; `CHILD_SPAWNED` claim was false (confirmed)
- Evidence: `hello.c` declares `CreateProcessA` but never calls it;
  `Apps/child.exe` ships in the initramfs (5 entries) but no process spawns
  it; no `CHILD_SPAWNED` marker exists anywhere in the tree (`child.c` prints
  `CHILD_OK`). `CHANGELOG.md` nevertheless claimed process creation was
  "Verified with `CHILD_SPAWNED` marker".
- Impact: `CreateProcessA`/`NtCreateProcess` (SSN `0x17`) have no automated
  coverage; the changelog overstated verification.
- Action taken: `CHANGELOG.md` corrected; docs mark the APIs "implemented
  (untested)". Coverage requires a sample that spawns `Apps/child.exe` and
  waits for `CHILD_OK`; tracked with
  [TASK-06](../in-progress/TASK-06-process-thread-and-handle-lifecycle.md)
  and [TASK-03](../in-progress/TASK-03-windows-compatibility-contract.md).

### V-04 — Documentation drift inventory (fixed by TASK-02)
- Evidence: cross-checked the tree at `89512f2` against the documentation.
- Fixed in this pass:
  - Stale paths: `pe/` → `crates/pe/`; `userland/ntdll`/`userland/kernel32`
    → `crates/wincompat/...`; `userland/kernel32/kernel32.def` →
    `crates/wincompat/kernel32/kernel32.def`; `kernel32/src/lib.rs` →
    `crates/wincompat/kernel32/src/lib.rs`; `xtask/src/qemu.rs` →
    `xtask/src/qemu/mod.rs`; `.agents/skills/add-syscall` and
    `five-coder-review` path fixes; `CONTRIBUTING.md` `pe/` reference.
  - Layout tables in `README.md` and `AGENTS.md` now describe `crates/` and
    the reduced `userland/` (C samples only).
  - Initramfs documented as five entries (was three).
  - Syscall tables synced with `crates/abi` (SSN `0x00..0x1C`) and the kernel
    dispatcher, including verification status per row.
  - Marker lists synced with `REQUIRED_MARKERS` in `xtask/src/qemu/mod.rs`.
  - COM2 test socket corrected to port 45458 chardev wiring
    (`xtask/src/qemu/stdin.rs`).
  - `subsystems/memory.md` no longer claims a single process;
    `subsystems/kernel.md` module map completed;
    `subsystems/filesystem.md` covers the writable in-memory FS and
    `NtQueryDirectoryFile`.
  - `CHANGELOG.md` SSN range corrected to `0x00..0x1C`.
  - `audit/README.md`: license/provenance records moved into the Audit
    records list instead of dangling after the rules section.
- Not changed: ADR `0003-syscall-abi.md` keeps its historical `0x00..0x11`
  range (ADRs are immutable; supersede with a new ADR when needed).

## Conclusion

The boot-test contract itself is green on both firmwares at `89512f2`. The
findings above are documentation-integrity issues plus two unverified
user-mode paths (V-02, V-03) that must not be described as tested until a
failing-test-first regression covers them. No task is marked Done on the
strength of this audit alone.