# Shakilla Source Code Ownership and Provenance Audit

**Audit date:** 2026-12-21  
**Repository:** [adhitiad/shakilla](https://github.com/adhitiad/shakilla)  
**Branch:** `main`  
**Reviewed HEAD:** `668285b903bbdf071317af424d00e059ed2dec9f`  
**Proposed individual Licensor:** **Adhitia Dwima** (name confirmed by the project owner in conversation)  
**Status:** REPOSITORY-LEVEL REVIEW COMPLETED; LEGAL OWNERSHIP OF EVERY SOURCE FILE NOT INDEPENDENTLY PROVEN

## 1. Executive conclusion

The GitHub evidence is consistent with one recorded project contributor account: all **30 commits** returned for the repository's complete visible commit history on the default branch have author/committer login `adhitiad`; the repository currently exposes only the `main` branch; no pull requests or GitHub Releases were returned in the inspected collections.

The current tree contains **146 tracked files**, including **75 Rust source files** and **2 C sample files**. A pattern-based scan of all 77 Rust/C source files found no per-file SPDX identifier, copyright ownership header, third-party license notice, explicit "copied from"/"adapted from" declaration, or source URL.

This is supportive evidence of a single-account development history and no disclosed code provenance issue in source headers. It is **not conclusive proof of sole authorship or exclusive economic-rights ownership**. Git authorship records can reflect the account that committed code, not necessarily the person who originally wrote or owns it. They cannot detect copy/paste, AI-generated or AI-assisted code, employer/client ownership, unpublished contributor work, or source material without attribution.

The project owner's declaration that the Shakilla code is self-authored is recorded. The repository-only review cannot independently verify that declaration for every line. Accordingly, **Adhitia Dwima is the proposed Licensor for source files whose rights he owns or is authorized to license; no blanket representation is made that every file in the repository has been cleared**.

## 2. Repository evidence

| Evidence | Observed result | Legal significance |
| --- | --- | --- |
| Repository owner | GitHub account `adhitiad` | Account control is not proof of personal copyright ownership. |
| Repository permission | Connected account has admin/maintain/push permissions | Establishes repository control, not ownership of every contribution. |
| Default branch | `main` | Snapshot reviewed at the HEAD SHA above. |
| Branches | One branch returned: `main` | No additional branch was available to review in the branch listing. |
| Commit history | 30 commit records returned; all have author and committer login `adhitiad` | One recorded GitHub identity. No independent author names were present in those records. |
| Pull requests | No pull requests returned in the all-state listing | No PR-based external contribution was found in the inspected PR collection. |
| GitHub Releases | No releases returned in the release listing | No release artefact was available for a separate release-content audit. |
| Tracked files | 146 blobs: 75 `.rs`, 2 `.c`, 49 `.md`, 9 `.toml`, 11 other files | Inventory scope for this review. |
| Third-party source references | WinRust, Storytold/Craft Anything, craft-libs, and Craft Wiki occur as research/documentation references | Their presence in documentation does not make their code a Shakilla dependency or component. No import of those repositories appears in the Cargo lockfiles. |

## 3. Source-code scan

All 77 tracked Rust and C files in the current tree were retrieved from GitHub blobs and scanned for common provenance/rights markers:

- `SPDX-License-Identifier`
- `Copyright`, `All rights reserved`
- `MIT License`, `Apache License`, `GNU General Public License`
- `copied from`, `adapted from`
- embedded `http://` or `https://` source references

**Result:** no such rights/provenance marker was identified in the scanned code files. Comments in the code do refer to technical interfaces and published standards (for example PE, Windows x64 layouts, UHCI and USB Video Class); those comments are descriptive rather than explicit source attribution.

This is a keyword/pattern scan, not a similarity analysis. It cannot establish that an implementation is original merely because no attribution marker exists. It also cannot identify code generated or substantially drafted by an AI coding tool, copied from an offline source, or adapted without a comment. Those matters require the project owner's file-level provenance declaration and, for uncertain files, source comparison.

## 4. Source tree classification

| Area | Contents | Initial provenance classification |
| --- | --- | --- |
| `kernel/src/**` | x86_64 architecture, interrupts, memory, process/scheduler, PE loading, syscalls, USB, filesystem, Windows ABI/environment | Shakilla implementation; recorded Git history points to `adhitiad`; individual origin not independently proven. |
| `crates/abi/src/**` | Shakilla kernel/userland ABI | Shakilla implementation; confirm no imported declarations/code beyond documented ABI and standards. |
| `crates/pe/src/**` | PE32/PE32+ parser | Shakilla implementation; perform similarity and standards/provenance check before exclusive relicensing. |
| `crates/wincompat/**` | `ntdll` and `kernel32` user-mode compatibility DLLs | Shakilla implementation; confirm all Windows-compatible declarations, export definitions, and ABI layouts were independently authored or appropriately sourced. |
| `xtask/src/**` | Build, lint, and QEMU tools | Shakilla tooling; direct dependencies are audited separately. |
| `userland/samples/*.c` | `hello.c`, `child.c` test programs | Local sample programs; no source attribution header found; owner declaration required. |
| `docs/**`, `.agents/**`, workflow/configuration files | Documentation, agent instructions, CI, and build configuration | No file-level source attribution audit was completed beyond tree and keyword checks. Confirm provenance and any AI or external template sources. |

## 5. Ownership determination matrix

| Source category | Can Adhitia Dwima license it under the proposed Shakilla license? | Required treatment |
| --- | --- | --- |
| Original source authored by Adhitia Dwima, outside employment/client/sponsorship obligations | Potentially yes | Retain private evidence and include in a signed rights-holder declaration. |
| Code authored by another person | Not automatically | Obtain an assignment or sufficient written license/CLA from the actual rights holder before relicensing it. |
| Code created as part of employment, client work, sponsored research, or a commissioned project | Not automatically | Review the applicable contract and obtain any employer/client/entity authorization required. |
| AI-generated or AI-assisted source | Not determined by Git metadata | Record the tool, extent of generated material, human changes, and applicable tool terms; obtain counsel's view before asserting exclusive ownership. |
| Standards-derived constants, ABI layouts, or protocol definitions | Cannot claim ownership of the standard itself | Document the normative source and separate original implementation from standard text, tables, or protected materials reproduced verbatim. |
| Crates.io dependencies | No | Exclude from Shakilla-owned materials; keep each crate under its own license and notices. |
| External projects cited only as research references | No code right is created by a citation | Do not copy code/assets without separate review and permission/license compliance. |

## 6. Specific issues to resolve

### O-01 — Git history is not a complete chain-of-title record

All visible commits use the `adhitiad` account, but the commits do not provide a signed authorship statement, employment status, assignment, or a line-level origin record. The repository's old MIT notice says `Copyright (c) 2026 Shakilla contributors`; that generic notice does not identify the legal owners or assign rights to Adhitia Dwima.

**Action:** produce a privately signed rights-holder declaration identifying the exact files/versions claimed as original works and confirming that they were not created under another party's ownership or control.

### O-02 — No file-level provenance or copyright headers

The 77 source files have no SPDX or copyright ownership headers. That omission does not invalidate ownership by itself, but it leaves maintainers and downstream recipients without a file-level rights record.

**Action:** after final license approval, establish a consistent copyright and license-header policy. Use a file-level provenance register first; do not add a blanket ownership header to a file until its provenance is confirmed.

### O-03 — Possible unrecorded source or AI assistance

Git records do not show whether code was first drafted by the owner, generated by an AI coding agent, copied from a website/book/example, or adapted from a different repository before the first commit.

**Action:** the owner must classify all source files as one of: `original-human`, `AI-assisted`, `adapted-from-source`, `third-party`, `generated`, or `unknown`. Keep external source URLs, license/version, relevant prompt/tool records if applicable, and the human modifications. Any `unknown` or `third-party` material must remain excluded from the new Shakilla license until cleared.

### O-04 — Standards and compatibility declarations

The code implements or mirrors published binary and hardware interfaces. Re-implementing a public interface is not the same as owning or distributing the normative standard's text, tables, or reference implementation.

**Action:** add a standards/source reference register for PE/COFF, Windows x64 ABI conventions, UEFI, PCI, USB UHCI, USB HID, and USB Video Class. Identify any verbatim tables, diagrams, or code copied from specifications or reference implementations.

### O-05 — Internal Cargo packages have no package-level license metadata

All eight inspected Cargo manifests (workspace root, six package manifests, and the userland workspace manifest) lack `license` and `license-file` fields.

**Action:** set machine-readable license metadata only after the Shakilla license has been finalized. For a custom license, use a properly included license file rather than inventing a standard SPDX identifier.

## 7. Required owner declaration

The following declaration should be reviewed and signed privately by Adhitia Dwima. Do not upload identity numbers, home address, or a scanned identity card to the public repository.

> I, Adhitia Dwima, declare that I have reviewed the source and asset provenance register for the specific Shakilla files listed in the attached schedule. For each item marked as original, I confirm that I personally authored it and that no employer, client, sponsor, contractor, co-author, or other party owns or controls the relevant economic rights, to the best of my knowledge and after reasonable inquiry. I have identified all third-party, generated, AI-assisted, and adapted material to the best of my knowledge and have not represented such material as exclusively mine. I will provide separate written authority for any material owned by another rights holder. This declaration does not claim ownership of third-party dependencies, standards, specifications, or other excluded materials.

The schedule should list file path, classification, original author, creation period, source/tool (if applicable), third-party material, license/permission evidence, and inclusion decision.

## 8. Activation decision

**Repository-level evidence review:** completed for the current public tree and visible Git history.

**Source originality and economic-rights chain of title:** not independently proven for every source file.

**Dependency metadata review:** recorded separately in [Rust Dependency License Inventory](2026-12-21-rust-dependency-license-inventory.md).

**Proposed Licensor:** Adhitia Dwima, limited to materials he owns or is legally authorized to license.

**New Shakilla Community Source License / CLA / Commercial License:** **KEEP DRAFT — DO NOT ACTIVATE YET** until the owner declaration, file-level provenance schedule, third-party source archive notices, CLA process, and legal review are completed.

A repository audit cannot replace legal advice or evidence from employers, clients, co-authors, third-party licensors, or the project owner.

## 9. File-level source provenance register

The 77 Rust/C source files are enumerated with their Git blob SHA, language, scan result, and required owner confirmation in [source-provenance-register.csv](source-provenance-register.csv). The register records the owner's self-authorship declaration as **not independently verified**; it does not convert that declaration into proof of ownership.
