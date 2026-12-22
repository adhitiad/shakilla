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
