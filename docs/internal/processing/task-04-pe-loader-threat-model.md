# TASK-04 Design Note — PE Loader Threat Model and Invariants

Status: design note for [TASK-04](../in-progress/TASK-04-pe-loader-hardening.md)
(phase 0). Implementation follows the phases listed at the end of this document.

## Scope and trust boundary

Shakilla loads two classes of PE bytes:

1. **Boot images** embedded in the initramfs (`System32/ntdll.dll`,
   `System32/kernel32.dll`, `Apps/hello.exe`, `Apps/child.exe`) — built in-repo.
2. **Child images** named by `NtCreateProcess` — resolved through the validated
   image-path contract (`syscalls/image.rs`) against the initramfs, loaded into
   a fresh child address space.

Even though today both sources are repository-controlled, the loader must not
assume trusted bytes: the parser and loader are hardened against **arbitrary
malformed input** so that a corrupted, hostile or future third-party image can
at worst fail with a structured error. The trust boundary is therefore the
byte slice handed to `loader::load_image`; everything inside it is untrusted.

Supported format: PE32+ x86_64 only (kernel policy). The `shakilla-pe` parser
structurally accepts PE32 (`0x10B`) headers but the kernel rejects them
before mapping. PE32-only loading, ARM64, .NET images and full Windows loader
parity are out of scope (TASK-04 scope statement).

## Threat surface and mitigations

| # | Surface | Hostile input | Mitigation | Error |
| --- | --- | --- | --- | --- |
| T1 | DOS header | missing `MZ`, `e_lfanew` out of range, buffer < 0x40 | bounds-checked `read_u32`; signature check; NT-offset `get` returns `None` | `InvalidDosSignature` / `InvalidPeSignature` / `BufferTooShort` |
| T2 | NT signature, COFF machine, optional magic | wrong `PE\0\0`, non-AMD64/I386 machine, magic other than `0x10B`/`0x20B` | explicit comparisons in `PeImage::parse`; kernel narrows to AMD64 + `0x20B` | `InvalidPeSignature` / `UnsupportedMachine` / `UnsupportedMagic` |
| T3 | COFF `number_of_sections` | huge count overflowing the section-table size computation, table past EOF | `checked_mul`/`checked_add` on the table extent; `section_end > data.len()` rejected | `BufferTooShort` / `InvalidSectionTable` |
| T4 | Optional header size | `SizeOfOptionalHeader` smaller than the fixed fields or smaller than the advertised directory area | directory-area consistency check: `DirectoryBase + 8 × NumberOfRvaAndSizes ≤ SizeOfOptionalHeader` | `InvalidOptionalHeader` (new) |
| T5 | `NumberOfRvaAndSizes` | directory count larger than the header can hold; index reads reaching into the section table | same check as T4; `data_directory` beyond the count returns the empty default | `InvalidOptionalHeader` (new) |
| T6 | Section raw data | `PointerToRawData + SizeOfRawData` past EOF, offset arithmetic overflow | `checked_add` + bounds against `data.len()` in `PeImage::parse` | `SectionDataOutOfBounds` (new) |
| T7 | Section virtual ranges | `VirtualAddress + max(VirtualSize, SizeOfRawData)` past `SizeOfImage`, arithmetic overflow | `checked_add` + bound against `SizeOfImage` in `PeImage::parse` | `SectionDataOutOfBounds` (new) |
| T8 | Section overlap | two sections claiming overlapping VA ranges (permissions would silently merge in `map.rs`) | `validate_section_overlaps` pairwise check, called by the kernel after its ≤96-section cap | `OverlappingSections` (new) |
| T9 | Alignments | `SectionAlignment ≠ 0x1000`, `FileAlignment` 0 or > 0x10000 | kernel policy checks in `loader/pe.rs` | `&'static str` policy errors |
| T10 | Image size | `SizeOfImage` 0 or > 256 MiB, `SizeOfHeaders` > `SizeOfImage` or past EOF | kernel policy checks in `loader/pe.rs` | `&'static str` policy errors |
| T11 | Import directory | descriptor/thunk loops never terminating, overlong DLL/symbol names, unresolved imports | bounded loops (512 descriptors, 65 536 thunks), 256-byte name cap, missing DLL / unresolved symbol abort the load | `imports:` errors |
| T12 | Export directory | forwarded exports (pointer inside the export directory), implausible name counts | forwarded exports rejected; name count capped at 65 536 | `exports:` errors |
| T13 | Relocation directory | block loops without progress, blocks past the directory, relocation targets outside the image, unknown types | block-size validation, `MAX_BLOCKS` cap, in-image target check, only `ABSOLUTE`/`HIGHLOW`/`DIR64` accepted | `reloc:` errors |
| T14 | Page protections | RWX sections weakening W^X | **implemented (phase 2):** RWX sections are rejected at parse time in `loader/pe.rs`, and the final protection step fails the load if any page ends up both writable and executable (`loader/map.rs` — the authoritative gate, because adjacent unaligned sections can merge onto one page without any single RWX section) | `pe: writable executable section violates W^X` / `loader: W^X violation: writable executable page` |
| T15 | Failure cleanup | partially mapped image left behind after a later failure | `NtCreateProcess` destroys the whole child address space (`teardown::destroy_space`) on any load failure; boot path halts via `init_failed`. `load_image` itself is documented as non-transactional. **Verified (phase 2)** by code review of `syscalls/processes.rs` and `process.rs`: every post-`map_image` failure path destroys the space or halts the boot | n/a |
| T16 | Arithmetic in the loader | `align_up`, entry/base RVA additions near `u64::MAX` | `checked_add` for entry computation; image size bounded by the 256 MiB cap before alignment | `loader:` errors |

## Invariants

- **I1 — No out-of-bounds read.** The parser only touches bytes through
  `checked_add` + `get`/`slice` bounds checks in `headers.rs`; every table walk
  re-validates its extent against `data.len()` before reading.
- **I2 — Checked arithmetic.** Every offset, size and extent computation uses
  `checked_add`/`checked_mul`/`checked_sub`; overflow is an error, never a
  wraparound. (Deliberate exceptions: the relocation `delta` is `wrapping_sub`
  by design, and patch values wrap like the Windows loader.)
- **I3 — Structured errors only.** The parser returns `PeError`; the kernel
  wrapper maps every variant to a `&'static str`. No `panic!`, `unwrap` or
  `expect` in parser or loader (enforced by `xtask lint` and clippy denies).
- **I4 — Valid images keep working.** The four shipped images parse, load and
  execute in ring 3; the QEMU BIOS+UEFI boot tests are the regression gate.
- **I5 — Section layout is canonical.** Raw data ranges lie inside the file,
  virtual ranges lie inside `SizeOfImage`, and no two sections overlap in VA
  space (I5a/I5b in `PeImage::parse`, I5c in `validate_section_overlaps`).
- **I6 — The optional header is self-consistent.** `SizeOfOptionalHeader`
  covers the fixed fields plus the advertised data-directory area.
- **I7 — Kernel policy is a strict subset of the format.** Everything the
  kernel rejects for policy reasons (machine, magic, alignments, caps, W^X)
  the parser either rejects structurally or the kernel rejects explicitly;
  there is no input class that passes both and then corrupts state.
- **I8 — Failures leave no residue.** A failed child load destroys the child
  address space including every page mapped before the failure
  (`destroy_space` frees all private `PAGE_USER` PML4 subtrees, TASK-06).
- **I9 — Bounded work.** All loader loops have hard caps (sections, blocks,
  descriptors, thunks, names); a hostile image cannot spin the kernel.
- **I10 — W^X.** Enforced (phase 2): no page of a loaded image is both
  writable and executable. RWX sections are rejected at parse time and the
  page-level gate in `map.rs` fails the load if any page would end up RWX
  (covers cross-section page merges from unaligned neighbours).

## Error taxonomy

`PeError` (parser, `crates/pe/src/error.rs`):

| Variant | Meaning | Kernel message prefix |
| --- | --- | --- |
| `BufferTooShort` | input truncated for a header or table | `pe: truncated header` |
| `InvalidDosSignature` | missing/short `MZ` header | `pe: missing MZ signature` |
| `InvalidPeSignature` | `PE\0\0` missing or `e_lfanew` out of range | `pe: missing PE signature` |
| `UnsupportedMachine` | COFF machine not AMD64/I386 | `pe: unsupported machine` |
| `UnsupportedMagic` | optional-header magic not `0x10B`/`0x20B` | `pe: unsupported optional header` |
| `InvalidSectionTable` | section table extent invalid or index out of range | `pe: invalid section table` |
| `InvalidOptionalHeader` (new) | header size or directory count inconsistent | `pe: invalid optional header` |
| `SectionDataOutOfBounds` (new) | section raw or virtual range outside bounds | `pe: section data out of bounds` |
| `OverlappingSections` (new) | sections overlap in VA space | `pe: overlapping sections` |

Kernel loader policy errors (`loader/pe.rs`, `map.rs`, `reloc.rs`,
`imports.rs`, `exports.rs`) remain `&'static str` with their existing prefixes.

## Supported feature matrix (target state after TASK-04)

| Feature | Support | Behavior |
| --- | --- | --- |
| PE32+ x86_64 images | Supported | parsed, mapped, relocated, imports resolved |
| PE32 (`0x10B`) images | Parser-only | kernel rejects `machine != AMD64` before mapping |
| Export directory (0), by name and ordinal | Supported | forwarded exports rejected |
| Import directory (1), by name and ordinal | Supported | missing DLL / unresolved symbol fails the load |
| Base relocation (5): `ABSOLUTE`, `HIGHLOW`, `DIR64` | Supported | other types rejected; images loaded off-base require the table |
| TLS directory (9) | Supported (callback chain) | **verified (phase 3):** `Apps/tls_fixture.exe` (hand-built, two callbacks, 40-byte `IMAGE_TLS_DIRECTORY64`) prints the required `TLS_CALLBACK_OK` marker; the chain is entered via ntdll's `RtlTlsStartThunk` because `SYSRET` clobbers RCX |
| Resource (2), exception (3), certificate (4), debug (6), architecture (7), global-ptr (8), IAT (12), reserved (15) | Ignored | entries accepted, never acted on |
| Load configuration (10) | **Rejected (implemented, phase 2)** | non-empty entry fails the load in `loader/pe.rs` |
| Bound imports (11) | **Rejected (implemented, phase 2)** | non-empty entry fails the load in `loader/pe.rs` |
| Delay imports (13) | **Rejected (implemented, phase 2)** | non-empty entry fails the load in `loader/pe.rs` |
| `.NET` / CLI header (14) | **Rejected (implemented, phase 2)** | non-empty entry fails the load in `loader/pe.rs` |
| Forwarded exports | Rejected | `exports: forwarded exports are not supported` |
| RWX sections | **Rejected (implemented, phase 2)** | W^X: section-level at parse time, page-level gate in `map.rs` |

All four shipped images were verified with `llvm-readobj` to carry zero
entries for directories 10/11/13/14 (`TLSTableRVA`, `LoadConfigTableRVA`,
`BoundImportRVA`, `DelayImportDescriptorRVA`, `CLRRuntimeHeaderRVA` all
`0x0`), so the rejection does not affect the boot path.

Directory bounds: supported-directory RVA+size are **not** pre-validated
against `SizeOfImage`. Every consumer (`exports.rs`, `imports.rs`, `reloc.rs`,
`tls.rs`) reads through bounds-checked address-space helpers, so an unmapped
target fails the load with a structured error; a mapped-but-foreign target can
only affect the loading process's own address space, never kernel memory.
Adding a strict `RVA + size ≤ SizeOfImage` check for the four implemented
directories is a candidate follow-up hardening item, not a phase-2 scope item.

## Test strategy

- **Host-side parser tests** (`crates/pe/tests/`, run with
  `cargo test -p shakilla-pe`): hand-built minimal PE32+/PE32 fixtures, every
  proper-prefix truncation must fail, and a deterministic corruption sweep
  (every byte position × a fixed mutation set) must never panic. Targeted
  tests pin each threat row T1–T8 to its error variant. No external fuzz
  dependency (rule 09); the corruption sweep is the deterministic stand-in.
- **Kernel policy** is exercised through the existing QEMU boot tests
  (`cargo run -p xtask -- test`, plus `--firmware uefi`): the four shipped
  images must keep loading (I4). Phase 2 rejections get conformance coverage
  where a userland-reachable path exists.
- **Lint/clippy gates**: `cargo run -p xtask -- lint` (500-line rule, no
  `unwrap`/`expect` under `crates/pe`, `kernel`, `crates/abi`, wincompat) and
  `cargo clippy` with the crate-level denies.

## Phase plan

1. **Phase 0 — done (2026-12-22).** This threat model and invariant list.
2. **Phase 1 — done (2026-12-22).** Parser hardening (T3–T8 gaps) +
   host-side fixture/corruption tests in `crates/pe` (22 tests, commit
   `e46b069` on `task-04-pe-loader-hardening`).
3. **Phase 2 — done (2026-12-22).** Kernel loader policy: W^X rejection (T14,
   two-level: parse-time section check + page-level gate in `map.rs`),
   unsupported-directory rejection (10/11/13/14 in `loader/pe.rs`), directory
   matrix and bounds documentation (this document +
   `architecture-overview.md`), failure-cleanup verification (T15).
4. **Phase 3 — done (2026-12-22).** TLS-directory fixture for K4
   verification: `Apps/tls_fixture.exe` (generated by `xtask/src/tls_fixture/`,
   self-validated with `shakilla-pe`), TLS wiring in the `NtCreateProcess`
   child path, the multi-callback chain-order fix and ntdll's
   `RtlTlsStartThunk` (SYSRET clobbers RCX). `TLS_CALLBACK_OK` is a required
   marker; `TLS_CALLBACK_FAIL` / `TLS_CALLBACK_BAD_ORDER` fail the run.
5. **Phase 4 — done (2026-12-22).** Docs sync (`api-reference.md` loader
   table/image facts/failure markers, `architecture-overview.md`, CHANGELOG,
   TASK-04 checklist reconciliation) and full verification. The fixture's
   preferred base now deliberately collides with `ntdll.dll` so every run
   exercises the fallback window and `apply_relocations` (DIR64 e2e); this
   exposed and drove the fix of a 32-bit `lea r9d` encoding bug in the
   fixture generator (REX.W restored).