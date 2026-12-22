# TASK-04 — PE Loader Hardening

- Priority: P1
- Status: In progress (phase 0-1 complete on `task-04-pe-loader-hardening`)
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

Remaining: phase 3 (TLS fixture / K4), phase 4 (api-reference sync + final
verification + PR).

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
