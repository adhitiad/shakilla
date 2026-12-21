# Shakilla Rights Holder and Code Provenance Audit

**Audit date:** 2026-12-21  
**Repository:** https://github.com/adhitiad/shakilla  
**Branch reviewed:** `main`  
**Proposed Licensor:** Adhitia Dwima (individual)  
**Status:** IDENTITY DECLARED; OWNERSHIP SCOPE NOT VERIFIED; LICENSE DRAFTS REMAIN INACTIVE

## 1. Purpose and limits

This is a preliminary repository-level rights and provenance review. It records the project owner's declaration that the proposed Licensor's legal name is **Adhitia Dwima** and that the project code was created by the project owner.

This report does not independently verify government identity, authorship of every file, ownership of every economic right, or permission to license third-party material. It is not a legal opinion and does not activate or replace any license.

No government ID number, private address, or other identity document is included in this public report. Any evidence requiring personal data should be retained privately and shared only with an authorized legal adviser or competent authority.

## 2. Repository evidence reviewed

The following facts were visible through the GitHub repository and connector review:

- Repository: `adhitiad/shakilla`, public visibility, default branch `main`.
- The connected GitHub identity `adhitiad` has administrator-level repository permission at the time of review.
- The inspected licensing commit `3e1330a6a3735a2c1167fec1015fac764261f183` records GitHub author and committer login `adhitiad`. The commit metadata returned no author name or email.
- The root Cargo workspace contains six members: `kernel`, `crates/pe`, `crates/abi`, `crates/wincompat/ntdll`, `crates/wincompat/kernel32`, and `xtask`.
- `Cargo.lock` contains 88 package records. This is a resolved dependency inventory, not a complete legal inventory of every source file, asset, generated file, or embedded third-party component.
- Direct dependency declarations visible in the reviewed manifests include `bootloader_api`, `linked_list_allocator`, `spin`, `bootloader`, `anyhow`, and `clap`. Other packages appear transitively in the lockfile.
- `LICENSE-MIT-LEGACY` preserves the previous MIT License text. The current `LICENSE`, CLA, and commercial agreement are custom drafts and explicitly state that they are not effective.

## 3. What this evidence does and does not establish

The GitHub account's administrator permission and commit attribution show control and activity in the repository. They do **not** prove that Adhitia Dwima is the legal author or economic-rights holder of every line of code.

The project owner's statement that the code is self-authored is recorded as a declaration. It still requires a file-level provenance check for:

1. code written personally by Adhitia Dwima;
2. code written by any other contributor, contractor, employer, client, university, or sponsored project;
3. copied, adapted, translated, or generated code from public repositories, tutorials, specifications, examples, AI outputs, or other sources;
4. third-party libraries and vendored source;
5. generated bindings, bootloader components, firmware interfaces, test fixtures, fonts, logos, icons, screenshots, and other assets; and
6. documentation or standards text reproduced from external sources.

A copyright or license grant can cover only the rights the Licensor actually owns or is authorized to license. Third-party components must remain under their own terms unless a valid separate permission or assignment exists.

## 4. Dependency and third-party review

The 88 package records in `Cargo.lock` must be checked against package metadata and source distribution notices. At minimum, the review must capture:

- package name, exact version, source, checksum, and direct/transitive relationship;
- declared SPDX license expression and license files;
- whether the package includes build scripts, generated code, bundled native code, or vendored assets;
- attribution and notice obligations;
- source-distribution, copyleft, patent, and redistribution conditions; and
- any package whose license is missing, ambiguous, custom, or incompatible with the proposed distribution model.

Recommended machine-assisted checks include `cargo metadata --locked`, `cargo-deny check licenses sources bans`, and an SPDX or CycloneDX SBOM. These checks support, but do not replace, manual inspection of source files and bundled assets.

Third-party projects previously mentioned as research references (including WinRust, Storytold/ArtCraft, and Craft Wiki) are not established as Shakilla components by their mention in project documentation. Their code, media, names, and assets must not be copied into Shakilla without a separate provenance and license review.

## 5. Contribution and historical MIT review

- Inspect the complete Git history, branches, tags, releases, pull requests, and imported archives for contributions by other people or organizations.
- Identify all files changed by each external contributor and determine whether the applicable license already grants the needed rights.
- Do not treat the presence of a draft CLA as an executed agreement. A CLA binds a contributor only after valid acceptance/signature by the contributor or authorized rights holder.
- Obtain a signed CLA or other adequate written authorization for new contributions that Shakilla intends to sublicense commercially.
- Determine which source snapshots and releases were previously distributed under MIT. A later repository change does not automatically withdraw permissions already granted for those copies or versions.
- Do not represent a new custom license as retroactively replacing prior MIT grants.

## 6. Legal position and activation gate

The proposed individual Licensor is **Adhitia Dwima**, based on the project owner's identity declaration. The proposed Licensor should make a signed rights declaration after completing the file-level review and should retain reasonable private evidence of identity and provenance.

Under Indonesia's Copyright Law (Law No. 28 of 2014), a rights transfer is governed by written-instrument requirements (including Article 16); licensing is addressed in Articles 80–83. Article 83 provides for recording a copyright license agreement and states the legal effect toward third parties when it is not recorded. Counsel should confirm the current procedure and apply it to the actual commercial license arrangement.

**Do not activate the new custom license until all of the following are checked:**

- [ ] Confirm Adhitia Dwima's legal identity against a reliable private identity document. Do not publish identity number or home address in this repository.
- [ ] Complete a file-level source-code and asset provenance register.
- [ ] Identify and resolve every external contributor, employer, client, sponsored-work, and contractor ownership issue.
- [ ] Produce and manually review a complete third-party component and license inventory for the exact release.
- [ ] Decide which files are owned/licensable by the proposed Licensor and explicitly exclude all others.
- [ ] Review prior MIT-distributed versions, tags, releases, and copies; preserve grants already made.
- [ ] Obtain legal review of the community license, CLA, commercial agreement, GitHub hosting/fork terms, termination, warranty, liability, consumer, and competition-law implications.
- [ ] Establish a private and auditable CLA execution and retention process.
- [ ] Complete the governing law, venue, notice, and commercial order-form terms.
- [ ] Publish a transition notice naming the covered files, exact commit/release, effective date, third-party exclusions, and treatment of prior MIT copies.
- [ ] Complete any required recording of commercial license agreements with the competent Indonesian authority.

## 7. Current conclusion

**Identity field:** populated with Adhitia Dwima as the proposed individual Licensor.

**Ownership authority:** not independently established for the complete repository.

**Third-party scope:** not yet fully inventoried.

**License activation:** **BLOCKED / NOT EFFECTIVE**.

The three licensing documents remain drafts. The repository should not advertise the custom community license or commercial license as effective until the activation gates above are completed.


## 9. Supplemental repository and dependency findings (2026-12-21)

The follow-up review is recorded in:
- [Source Code Ownership and Provenance Audit](2026-12-21-source-code-ownership-audit.md)
- [Rust Dependency License Inventory](2026-12-21-rust-dependency-license-inventory.md)

Key results at `main` HEAD `668285b903bbdf071317af424d00e059ed2dec9f`:
- 146 tracked files: 75 Rust source files, 2 C samples, 49 Markdown files, 9 TOML files, and 11 other files.
- 30 visible commit records all use GitHub author/committer login `adhitiad`; only `main` was listed as a branch; the inspected PR and release collections returned no entries.
- A pattern scan of all 77 Rust/C source files found no SPDX/copyright headers, embedded license text, explicit copied/adapted-from marker, or source URL. This is not a similarity/originality test.
- Root `Cargo.lock`: 88 package records, including 6 local workspace packages and 82 registry crates. Separate `userland/Cargo.lock`: 3 local package records and no registry crates.
- 82 exact crate-version license metadata records are catalogued separately. Four package versions use legacy slash-form license metadata; `unicode-ident` includes an additional Unicode-3.0 condition; `r-efi` offers LGPL as one of several OR alternatives.
- All eight inspected Cargo manifests omit `license` and `license-file`; current CI has no cargo-deny check.

**Updated conclusion:** the repository-level inventory and published dependency-metadata review are completed. A legal chain-of-title determination for all source files is not complete: Git metadata does not prove authorship or economic-rights ownership, and the owner must still sign the file-level provenance declaration/schedule. The custom LICENSE, CLA, and Commercial License remain drafts and are not activated.
