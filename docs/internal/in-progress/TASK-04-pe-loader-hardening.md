# TASK-04 — PE Loader Hardening

- Priority: P1
- Status: Not started
- Audit: A-04
- Depends on: TASK-05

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
