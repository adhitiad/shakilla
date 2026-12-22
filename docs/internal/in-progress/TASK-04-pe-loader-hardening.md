# TASK-04 — PE Loader Hardening

- Priority: P1
- Status: In progress (phases 0-3 complete on `task-04-pe-loader-hardening`)
- Audit: A-04
- Depends on: TASK-05

## Progress note (2026-12-22, phases 0-1)

Design decisions locked before implementation:

- Parser tests: host-side `#[cfg(test)]`/integration fixtures plus a
  deterministic corruption sweep; **no new dependencies** (rule 09).
- W^X: executable+writable (RWX) sections will be **rejected** (phase 2).
- Unsupported directories (delay imports, bound imports, load config):
  images containing them will be **rejected** (phase 2).
- K4: a TLS-directory fixture image will be built (phase 3).

Phase 0 delivered the threat model and invariant list:
[`processing/task-04-pe-loader-threat-model.md`](../processing/task-04-pe-loader-threat-model.md)
(threat rows T1-T16, invariants I1-I10, error taxonomy, supported-feature
matrix, test strategy, phase plan).

Phase 1 hardened the parser and added host-side tests:

- `crates/pe/src/error.rs`: new `PeError` variants `InvalidOptionalHeader`,
  `SectionDataOutOfBounds`, `OverlappingSections` (Display updated; the
  kernel mapping in `kernel/src/loader/pe.rs` extended accordingly).
- `crates/pe/src/loader.rs`: `PeImage::parse` now validates that the
  advertised data-directory area fits inside `SizeOfOptionalHeader`
  (T4/T5), and validates every section's raw-data range against the file and
  its virtual span against `SizeOfImage` in one linear pass (T6/T7).
  `section()` uses checked multiplication. New
  `validate_section_overlaps()` pairwise check (T8), called by the kernel
  after its ≤96-section cap so the O(n²) work stays bounded (I9).
- `kernel/src/loader/pe.rs`: the inline per-section range loop moved into the
  parser (single source of truth); overlap validation wired in after the
  section-count cap. Kernel policy behavior for the four shipped images is
  unchanged (verified by the QEMU boot tests).
- Tests (`crates/pe/tests/`, run with `cargo test -p shakilla-pe`):
  `common/mod.rs` builds minimal valid PE32+ and PE32 fixtures byte by byte;
  `parse_conformance.rs` (5 tests) pins the positive path, accessors,
  directory defaults and TLS-directory default; `parse_hostile.rs` (17 tests)
  covers every proper-prefix truncation, a deterministic byte-corruption
  sweep (never panics; accepted images survive overlap/directory/section
  reads), and targeted rejections for T1-T8 including arithmetic-overflow
  and overlap cases.

Phase 1 verification (2026-12-22): `cargo test -p shakilla-pe` 22 passed;
`cargo clippy -p shakilla-pe --all-targets` clean; `cargo clippy
-p shakilla-kernel` exit 0 (only the quarantined USB `static_mut_refs`
warnings, owned by TASK-09/15); `cargo run -p xtask -- lint` 119 files OK;
QEMU BIOS and UEFI tests passed with all required markers and exit code 33.
Logs: `E:\opencode\tmp\task04\bios-phase1.log`, `uefi-phase1.log`.

Remaining: phase 2 (kernel W^X + unsupported-directory rejection), phase 3
(TLS fixture / K4), phase 4 (docs sync + final verification).

## Progress note (2026-12-22, phase 2)

Phase 2 implemented the kernel loader policy on top of phase 1:

- **W^X enforcement (T14), two levels.** `kernel/src/loader/pe.rs` rejects
  sections whose characteristics are both `IMAGE_SCN_MEM_EXECUTE` and
  `IMAGE_SCN_MEM_WRITE` at parse time
  (`pe: writable executable section violates W^X`). `kernel/src/loader/map.rs`
  adds the authoritative page-level gate: the final protection step fails the
  load with `loader: W^X violation: writable executable page` if any page ends
  up both writable and executable, covering cross-section page merges from
  adjacent unaligned sections. `FLAG_USER_RWX` remains only as the temporary
  step-1 reservation flag (documented as such); no final page can be RWX.
- **Unsupported-directory rejection.** `loader/pe.rs` rejects images
  advertising a non-empty load-configuration (10), bound-import (11),
  delay-import (13) or .NET CLI-header (14) directory before any mapping
  happens (`pe: unsupported data directory`). The loader implements export
  (0), import (1), base-relocation (5) and TLS (9); all other directories are
  ignored. Evidence: all four shipped images carry zero entries for the
  rejected directories (`llvm-readobj`, directories 10/11/13/14 + TLS all
  `0x0`), so the boot path is unaffected.
- **Directory matrix and bounds documentation.** The supported-feature matrix
  in the threat model now marks every rejection as implemented, documents the
  ignored directories, and records the bounds policy: supported-directory
  RVA+size are not pre-validated against `SizeOfImage`; every consumer reads
  through bounds-checked address-space helpers, so unmapped targets fail the
  load and mapped-but-foreign targets can only affect the loading process's
  own address space. A strict `RVA + size ≤ SizeOfImage` check is recorded as
  a candidate follow-up hardening item.
- **Failure-cleanup verification (T15).** Code review of
  `syscalls/processes.rs` and `process.rs` confirms every post-`map_image`
  failure path destroys the child address space (`teardown::destroy_space`) or
  halts the boot via `init_failed`; `load_image` itself remains documented as
  non-transactional.
- **Docs synced:** `docs/public/architecture-overview.md` (PE loader section:
  `loader/pe.rs` and `map.rs` bullets updated, new data-directory matrix
  bullet, the stale "No W^X policy is enforced" sentence removed) and the
  threat model (T14/T15 rows, I10, matrix, phase plan).

Phase 2 verification: see the commit message and the QEMU logs under
`E:\opencode\tmp\task04\` (BIOS + UEFI, exit code 33, all required markers).

## Progress note (2026-12-22, phase 3 — closes K4)

Phase 3 verifies the TLS-callback path end-to-end with a real TLS directory:

- **Fixture.** `Apps/tls_fixture.exe` is a hand-built minimal PE32+ (preferred
  base `0x160000000`, console subsystem) with two TLS callbacks, an import
  directory resolving `WriteFile`/`ExitProcess` from `kernel32.dll`, one DIR64
  base relocation for the expected-base slot, no RWX sections and no
  unsupported directories. It is generated deterministically by the new
  `xtask/src/tls_fixture/` module (hand-assembled machine code with disp32 and
  jump fixups) and **self-validated before packing** with `shakilla-pe` plus
  the kernel-policy rules (structural parse, overlaps, TLS/import/relocation
  directories present, no RWX, rejected directories empty, descriptor-content
  checks). An inspection copy lands in `target/userland/samples/`.
- **Runtime verification.** Callback 1 records RCX (DllHandle), RDX (reason)
  and R8 (Reserved); callback 2 verifies callback 1 ran first (chain order)
  and records its reason; the entry point verifies everything — DllHandle
  equals the relocation-patched image base, both reasons equal
  `DLL_PROCESS_ATTACH`, Reserved is 0 — and prints `TLS_CALLBACK_OK`,
  `TLS_CALLBACK_FAIL` or `TLS_CALLBACK_BAD_ORDER`. Marker wiring:
  `TLS_CALLBACK_OK` is a required marker; the failure strings are failure
  markers.
- **Kernel: TLS in the child path.** `NtCreateProcess` now runs
  `loader::tls::setup_tls_callbacks` (reason `DLL_PROCESS_ATTACH`) on the
  child's main-thread frame before the thread is published; a failure destroys
  the child address space and returns `STATUS_INVALID_PARAMETER` with a serial
  diagnostic. Images without a TLS directory keep their original frame; the
  boot path is unchanged in behavior.
- **Kernel: chain-order fix.** `setup_tls_callbacks` built the
  return-address chain as `[EntryPoint, Callback_N..Callback_1]`, so the first
  callback's RET landed on the entry point and skipped callbacks 2..N (the
  old layout only worked for a single callback). The stack now holds the
  remaining callbacks in order followed by the entry point, RIP starts at
  callback 1, and the module documentation matches.
- **ntdll: `RtlTlsStartThunk`.** Every scheduled thread (including a child's
  main thread) enters user mode via `SYSRET`, which clobbers RCX with the user
  RIP — the same hazard `RtlUserThreadStartThunk` documents. The kernel now
  passes DllHandle in R10 and the first callback in R9; the thunk rebuilds
  the Windows callback contract (RCX = DllHandle, RDX = reason,
  R8 = Reserved = 0). The boot path (`IRETQ`) uses the same thunk.
- **Defects found and fixed while verifying** (each caught by the QEMU
  conformance run, fixed at the root cause, never by weakening the test):
  1. The import descriptor initially overlapped the relocation-block region —
     the loader walks descriptors until a 20-byte zero terminator, so the
     fixture keeps a real terminator and the reloc block moves after it
     (`.rdata` VSize 0x180).
  2. The generator wrote u64 constants with `to_le_bytes()` where the PE
     format requires 4-byte fields (descriptor, reloc block) — explicit
     `as u32` casts plus validator content checks now pin the widths.
  3. The disp32 fixup computed displacements from the field end instead of the
     instruction end — fixups now carry the trailing-immediate size.
  4. The TLS directory Size field was 48; real Windows x64 DLLs report 40
     (`IMAGE_TLS_DIRECTORY64`, verified with `llvm-readobj` on system DLLs) —
     the fixture and the kernel's 48-byte read buffer both use 40 now.
- **Conformance.** `conform:tls_fixture_*` checks in `conformance_proc.c`
  spawn the fixture, wait on the process handle and check the child identity;
  the fixture's own markers carry the callback/register correctness.
- **Evidence.** BIOS + UEFI QEMU tests pass with `TLS_CALLBACK_OK` and all
  prior markers, exit code 33 (`E:\opencode\tmp\task04\bios-phase3f.log`,
  `uefi-phase3b.log`). `llvm-readobj` on the fixture: `TLSTableRVA 0x2070`
  size `0x28`, import `0x20D0`/`0x14`, reloc `0x20F8`/`0xA` with one `DIR64`
  at `0x2068`, sections `.text` RX / `.rdata` R / `.data` RW (no RWX),
  rejected directories zero (`phase3-binary-evidence.txt`). The ntdll export
  table now includes `RtlTlsStartThunk`. `cargo deny check` passes with the
  new `xtask → shakilla-pe` path dependency (internal, MIT, dependency-free).

Remaining: phase 4 (checklist reconciliation, CHANGELOG, final verification
gate, PR).

## Objective
Make PE32+ x86_64 parsing and loading reject malformed input safely and apply documented memory protections.

## Scope
- Audit DOS/NT headers, optional header, section table, data directories, imports, exports, relocations, and arithmetic.
- Validate offsets, lengths, alignments, image bounds, section overlaps, and integer overflow before reads or mappings.
- Define and test behavior for unsupported forwarded exports, delay imports, bound imports, TLS, load config, and malformed relocation blocks.
- Review W^X policy and whether writable-executable sections are accepted intentionally.
- Add fuzz/property tests for the allocation-free PE parser where feasible.

## Checklist
- [ ] Create a PE loader threat model and invariant list.
- [ ] Add malformed/truncated header fixtures, including deterministic damaged-input cases.
- [ ] Add overflow, overlap, alignment, and out-of-range directory tests.
- [ ] Add import-by-name and import-by-ordinal edge cases.
- [ ] Add relocation edge cases and unsupported-type rejection tests.
- [ ] Verify section mapping and final page permissions.
- [ ] Verify failure cleanup leaves no leaked frames/mappings.
- [ ] Run parser tests, lint, BIOS and UEFI QEMU tests.
- [ ] Update API reference with exact supported directories and limitations.

## External reference
See [External Reference Review](../audit/2026-12-21-external-reference-review.md). The `craft-libs` project documents hostile-input testing patterns in its test support, including truncated and seeded damaged fixtures. Treat this only as a test-design reference. Do not add its crates as kernel dependencies without a separate `no_std`, target, dependency, and license review.

## Acceptance criteria
Malformed PE input returns structured errors without panic, out-of-bounds access, kernel corruption, or leaked mappings. Valid supported PE fixtures continue to execute in ring 3.

## Out of scope
PE32, ARM64, .NET, or full Windows loader parity.
