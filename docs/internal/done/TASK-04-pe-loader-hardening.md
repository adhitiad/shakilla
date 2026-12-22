# TASK-04 — PE Loader Hardening

- Priority: P1
- Status: Done — PR #8 merged into `main` (merge commit `d8ceeb4`; post-merge fix `1b7d1e0`); evidence recorded in [done/README.md](README.md)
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

- [x] Create a PE loader threat model and invariant list. — `docs/internal/processing/task-04-pe-loader-threat-model.md` (T1–T16, I1–I10, error taxonomy, feature matrix).
- [x] Add malformed/truncated header fixtures, including deterministic damaged-input cases. — `crates/pe/tests/`: byte-built PE32+/PE32 fixtures, every-proper-prefix truncation loop, deterministic byte-corruption sweep (12 288 parses, never panics), targeted rejections per threat row.
- [x] Add overflow, overlap, alignment, and out-of-range directory tests. — Host tests: raw-pointer/section-table overflow, VA past `SizeOfImage`, section overlap, optional-header size and directory-count inconsistencies. Alignment/caps (`0x1000` section alignment, file alignment, 96 sections, 256 MiB) are kernel policy in `loader/pe.rs` verified by the boot tests.
- [x] Add import-by-name and import-by-ordinal edge cases (by-ordinal coverage limitation recorded). — By-name is verified end-to-end (fixture + child samples resolve real kernel32 imports). By-ordinal (thunk bit 63) resolution is implemented in `imports.rs`/`exports.rs` but has no automated coverage: pinning a resolvable ordinal would require the kernel32 export base, which is not stable across rebuilds. Recorded as a known limitation.
- [x] Add relocation edge cases and unsupported-type rejection tests (DIR64 e2e; malformed-block coverage limitation recorded). — `DIR64` application is verified end-to-end (the fixture always loads via the fallback window now). Malformed-block and unsupported-type rejection are implemented in `reloc.rs` (block-size validation, `MAX_BLOCKS` cap, in-image target check, type whitelist) but have no automated coverage: there is no userland path to inject a malformed PE (initramfs-only). Recorded as a known limitation.
- [x] Verify section mapping and final page permissions. — Fixture sections map RX/R/RW (no RWX possible: parse-time section rejection plus the `map.rs` page-level W^X gate).
- [x] Verify failure cleanup leaves no leaked frames/mappings. — T15: every post-`map_image` failure path in `NtCreateProcess` destroys the child address space (`teardown::destroy_space`).
- [x] Run parser tests, lint, BIOS and UEFI QEMU tests. — See Verification.
- [x] Update API reference with exact supported directories and limitations. — `api-reference.md` PE loader table + image facts + unsupported list; `architecture-overview.md` directory matrix.

## Verification (final, phase 4)

- `cargo test -p shakilla-pe` — 22 passed (5 conformance + 17 hostile).
- `cargo run -p xtask -- lint` — 121 source files OK.
- `cargo clippy -p shakilla-pe --all-targets` — clean.
- `cargo deny check` — advisories/bans/licenses/sources ok.
- QEMU BIOS — exit code 33, all required markers including `TLS_CALLBACK_OK`.
- QEMU UEFI — exit code 33, same markers.
- Binary evidence: `llvm-readobj` on `target/userland/samples/tls_fixture.exe` (ImageBase `0x180000000`, one DIR64 relocation at `0x2068`, RX/R/RW sections, rejected directories zero).
- Log files: `E:\opencode\tmp\task04\bios-phase4-fix.log`, `uefi-phase4.log`.

## Acceptance criteria

Malformed PE input returns structured errors without panic, out-of-bounds access, kernel corruption, or leaked mappings. Valid supported PE fixtures continue to execute in ring 3.

## External reference

See [External Reference Review](../audit/2026-12-21-external-reference-review.md).

## Out of scope

PE32, ARM64, .NET, or full Windows loader parity.

---