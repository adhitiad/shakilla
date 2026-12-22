# Shakilla License and Dependency Compliance Audit

**Audit date:** 2026-12-21
**Repository:** [adhitiad/shakilla](https://github.com/adhitiad/shakilla)
**Branch:** `task-05-syscall-boundary-audit`
**Reviewed HEAD:** `992da7e904a1ce2258739dd0504e3e46e12b5e60`
**Method:** tool results only (`cargo deny`, `cargo audit`, `git log`, manifest reads). No speculative license or CLA claims.

## 1. Scope

This audit covers:

1. Recursive dependency license verification (`cargo deny`).
2. Strong-copyleft contamination check (GPL/AGPL/LGPL).
3. Module-hierarchy audit for core subsystems.
4. Contributor License Agreement (CLA) status.
5. Dual-licensing scheme readiness for commercial paid use.
6. Third-party copyright notice handling.

Related prior audits:
[Rust Dependency License Inventory](2026-12-21-rust-dependency-license-inventory.md),
[Source Code Ownership Audit](2026-12-21-source-code-ownership-audit.md).

## 2. Tool versions

| Tool | Version |
| --- | --- |
| cargo | 1.103.0-nightly (27b02cce6 2026-12-18) |
| cargo-deny | 0.22.3 |
| cargo-audit | 0.23.0 |

## 3. Recursive dependency verification (`cargo deny check`)

Before this audit the repository had **no `deny.toml`**, so `cargo deny check`
failed: every dependency license was "not explicitly allowed" and the six
internal manifests were "unlicensed".

Actions taken in this audit:

- Added `deny.toml` with an allow list of the permissive licenses actually
  present: `MIT`, `Apache-2.0`, `Unlicense`, `Unicode-3.0`,
  `Apache-2.0 WITH LLVM-exception`. Any license outside this list (including
  GPL/AGPL/LGPL) fails the check.
- Added `license = "MIT"` to the six internal manifests (`kernel`,
  `crates/abi`, `crates/pe`, `crates/wincompat/ntdll`,
  `crates/wincompat/kernel32`, `xtask`), matching the only effective license
  text in force (`LICENSE-MIT-LEGACY`). The draft SCSL identifier was **not**
  asserted because it is not yet effective.

Result after changes:

```
advisories ok, bans ok, licenses ok, sources ok
(exit code 0)
```

The check is recursive: it walks the full `Cargo.lock` graph (88 package
records, 82 third-party), not only the six direct dependencies.

## 4. Strong-copyleft contamination check

From the dependency inventory and the `cargo deny` license output:

- **No dependency declares a mandatory GPL/AGPL/LGPL-only license.**
- All 82 third-party package versions resolve to permissive MIT and/or
  Apache-2.0 choices, with `Unlicense` and `Unicode-3.0` as secondary options.
- `r-efi 7.2.0` declares `MIT OR Apache-2.0 OR LGPL-2.1-or-later`. Because the
  expression is an OR with permissive alternatives, the LGPL option is **not**
  mandatory; the permissive option is selected. This is not contamination.

**Conclusion:** no strong-copyleft dependency contaminates the license.

## 5. Module hierarchy audit

Verified by reading each manifest:

| Subsystem | External dependencies | Copyleft risk |
| --- | --- | --- |
| `crates/abi` | none | none |
| `crates/pe` | none | none |
| `crates/wincompat/ntdll` | only `shakilla-abi` | none |
| `crates/wincompat/kernel32` | only `shakilla-abi` | none |
| `kernel` (core) | `bootloader_api`, `linked_list_allocator`, `spin` (all permissive) | none |

Core subsystems are free of incompatible dependencies. Rule 09 now forbids
adding copyleft or unlisted licenses to these layers.

## 6. Contributor License Agreement (CLA) status

- `git log` shows a single recorded author across all commits: `adhitiad`.
- `CONTRIBUTOR_LICENSE_AGREEMENT.md` is marked **DRAFT 0.1 — NOT EFFECTIVE —
  DO NOT SIGN**. No activation notice or signed-record process exists yet.

**CLA status: UNVERIFIED / NOT ACTIVATED.** The CLA document's presence in the
repository does not make it an effective process. Per rule 09, PRs cannot be
merged until the CLA process is activated and each author's record is verified.
This is a blocking gate for merge, not a violation attributed to a specific
contributor.

## 7. Dual-licensing scheme readiness

| Component | File | Status |
| --- | --- | --- |
| Open-source (legacy) | `LICENSE-MIT-LEGACY` | **Effective** for previously distributed copies |
| Community source | `LICENSE` (SCSL) | **DRAFT — NOT EFFECTIVE** |
| Commercial paid | `COMMERCIAL_LICENSE.md` | **DRAFT — NOT EFFECTIVE** |

**The dual-licensing scheme does not currently support commercial paid use**,
because both the community and commercial licenses are drafts marked not
effective. The open-source (MIT) side remains in force for existing copies and
must not be retroactively narrowed (rule 10). Commercial licensing cannot be
offered until the rights holder, ownership, third-party rights, and a written
transition notice are completed and counsel-reviewed.

## 8. Third-party copyright notices

- The dependency inventory records that several crates carry conjunctive or
  multi-option notices (for example `unicode-ident` requires the `Unicode-3.0`
  notice; slash-notation crates need both license files retained).
- A bundling mechanism now exists: `cargo-about` (configured by `about.toml`,
  rendered by `THIRD-PARTY-NOTICES.hbs`) generates `THIRD-PARTY-NOTICES.md`
  from the exact `Cargo.lock`. Verified locally: 72 third-party crates across
  the Apache-2.0, MIT and Unicode-3.0 license texts, reproduced verbatim.
- Target-specific dependencies Shakilla does not build for any of its targets
  (for example the `wasm-bindgen`/`js-sys`/`futures-*` family) are not bundled
  and are therefore not listed.
- The release workflow regenerates the notices for every release bundle and the
  CI `license-audit` job fails if the committed `THIRD-PARTY-NOTICES.md` drifts
  from `Cargo.lock`. Notices are included **without modification**.

## 9. Security advisories (`cargo audit`)

- One warning: `bincode 1.3.3` is unmaintained (`RUSTSEC-2025-0141`). It is a
  transitive build dependency of `xtask` only and is not linked into the
  kernel or shipped DLLs. Recorded, not blocking.
- No security vulnerabilities reported.

## 10. Enforcement added

- `deny.toml` license/ban policy.
- `about.toml` + `THIRD-PARTY-NOTICES.hbs` — cargo-about configuration and
  template; `THIRD-PARTY-NOTICES.md` is the generated notices file.
- `.agents/rules/09-license-audit.md` — recursive dependency audit, copyleft
  ban, module hierarchy, new-file dual-license clause, third-party notices,
  CLA gate, automatic PR blocking.
- `.agents/rules/10-license-retroactivity.md` — no retroactive license changes.
- `.agents/rules/08-pr-merge-gate.md` — added stage 6 (license/dependency/CLA).
- `.github/workflows/ci.yml` — new `license-audit` job runs `cargo deny check`,
  `cargo audit`, and a third-party-notices drift check on every push/PR.
- `.github/workflows/release.yml` — regenerates and bundles
  `THIRD-PARTY-NOTICES.md` into every release artifact.
- `docs/internal/release-checklist.md` — added a license/compliance gate
  section covering commercial-licensing and notices.

## 11. Blocking decisions

| Gate | Result | Action |
| --- | --- | --- |
| Copyleft dependency | none found | pass |
| Recursive license check | pass after `deny.toml` + manifests | pass |
| CLA verification | unverified / not activated | **block merge until activated** |
| Commercial paid licensing | drafts not effective | **do not offer until finalized** |
| Third-party notices | mechanism built and verified; bundle at release time | **resolved by tooling** |

This is a repository and dependency metadata audit, not a legal opinion.