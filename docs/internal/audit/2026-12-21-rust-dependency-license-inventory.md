# Shakilla Rust Dependency License Inventory

**Audit date:** 2026-12-21  
**Repository:** [adhitiad/shakilla](https://github.com/adhitiad/shakilla)  
**Branch:** `main`  
**Reviewed commit:** `668285b903bbdf071317af424d00e059ed2dec9f`  
**Status:** LOCKFILE + PUBLISHED LICENSE-METADATA REVIEW COMPLETED; SOURCE-ARCHIVE NOTICE CHECK PARTIAL

## 1. Scope and counting

The root `Cargo.lock` contains **88 package records**: 6 local Shakilla workspace packages and **82 third-party crates** resolved from the crates.io registry. The separate `userland/Cargo.lock` contains only three local Shakilla package records and no registry packages.

The 82 third-party entries below are the exact package names and versions recorded in the root lockfile. License values are the version-specific license metadata returned by crates.io for those exact versions, not an assumption based on the package's current latest release.

There are **6 direct third-party dependencies** in the workspace manifests: `anyhow`, `bootloader`, `bootloader_api`, `clap`, `linked_list_allocator`, and `spin`. The remaining 76 third-party package records are transitive, platform-specific, or build/test-related lockfile entries. A lockfile entry alone does not prove that a crate is linked into every Shakilla binary or shipped product.

## 2. Exact lockfile inventory

| Crate | Locked version | Published license metadata | Dependency role |
| --- | --- | --- | --- |
| [`anstream`](https://crates.io/crates/anstream/1.0.1) | `1.0.1` | `MIT OR Apache-2.0` | Transitive |
| [`anstyle`](https://crates.io/crates/anstyle/1.0.15) | `1.0.15` | `MIT OR Apache-2.0` | Transitive |
| [`anstyle-parse`](https://crates.io/crates/anstyle-parse/1.0.1) | `1.0.1` | `MIT OR Apache-2.0` | Transitive |
| [`anstyle-query`](https://crates.io/crates/anstyle-query/1.1.6) | `1.1.6` | `MIT OR Apache-2.0` | Transitive |
| [`anstyle-wincon`](https://crates.io/crates/anstyle-wincon/3.0.12) | `3.0.12` | `MIT OR Apache-2.0` | Transitive |
| [`anyhow`](https://crates.io/crates/anyhow/1.0.105) | `1.0.105` | `MIT OR Apache-2.0` | Direct |
| [`bincode`](https://crates.io/crates/bincode/1.3.3) | `1.3.3` | `MIT` | Transitive |
| [`bitflags`](https://crates.io/crates/bitflags/1.3.2) | `1.3.2` | `MIT/Apache-2.0` | Transitive |
| [`bitflags`](https://crates.io/crates/bitflags/2.13.2) | `2.13.2` | `MIT OR Apache-2.0` | Transitive |
| [`bitvec`](https://crates.io/crates/bitvec/1.1.1) | `1.1.1` | `MIT` | Transitive |
| [`bootloader`](https://crates.io/crates/bootloader/0.11.17) | `0.11.17` | `MIT OR Apache-2.0` | Direct |
| [`bootloader-boot-config`](https://crates.io/crates/bootloader-boot-config/0.11.17) | `0.11.17` | `MIT OR Apache-2.0` | Transitive |
| [`bootloader_api`](https://crates.io/crates/bootloader_api/0.11.17) | `0.11.17` | `MIT OR Apache-2.0` | Direct |
| [`bumpalo`](https://crates.io/crates/bumpalo/3.20.4) | `3.20.4` | `MIT OR Apache-2.0` | Transitive |
| [`byteorder`](https://crates.io/crates/byteorder/1.5.1) | `1.5.1` | `Unlicense OR MIT` | Transitive |
| [`cfg-if`](https://crates.io/crates/cfg-if/1.0.5) | `1.0.5` | `MIT OR Apache-2.0` | Transitive |
| [`clap`](https://crates.io/crates/clap/4.6.10) | `4.6.10` | `MIT OR Apache-2.0` | Direct |
| [`clap_builder`](https://crates.io/crates/clap_builder/4.6.10) | `4.6.10` | `MIT OR Apache-2.0` | Transitive |
| [`clap_derive`](https://crates.io/crates/clap_derive/4.6.9) | `4.6.9` | `MIT OR Apache-2.0` | Transitive |
| [`clap_lex`](https://crates.io/crates/clap_lex/1.1.2) | `1.1.2` | `MIT OR Apache-2.0` | Transitive |
| [`colorchoice`](https://crates.io/crates/colorchoice/1.0.6) | `1.0.6` | `MIT OR Apache-2.0` | Transitive |
| [`crc`](https://crates.io/crates/crc/3.4.0) | `3.4.0` | `MIT OR Apache-2.0` | Transitive |
| [`crc-catalog`](https://crates.io/crates/crc-catalog/2.5.0) | `2.5.0` | `MIT OR Apache-2.0` | Transitive |
| [`errno`](https://crates.io/crates/errno/0.3.15) | `0.3.15` | `MIT OR Apache-2.0` | Transitive |
| [`fastrand`](https://crates.io/crates/fastrand/2.5.0) | `2.5.0` | `Apache-2.0 OR MIT` | Transitive |
| [`fatfs`](https://crates.io/crates/fatfs/0.3.6) | `0.3.6` | `MIT` | Transitive |
| [`funty`](https://crates.io/crates/funty/2.0.0) | `2.0.0` | `MIT` | Transitive |
| [`futures-core`](https://crates.io/crates/futures-core/0.3.34) | `0.3.34` | `MIT OR Apache-2.0` | Transitive |
| [`futures-task`](https://crates.io/crates/futures-task/0.3.34) | `0.3.34` | `MIT OR Apache-2.0` | Transitive |
| [`futures-util`](https://crates.io/crates/futures-util/0.3.34) | `0.3.34` | `MIT OR Apache-2.0` | Transitive |
| [`getrandom`](https://crates.io/crates/getrandom/0.4.4) | `0.4.4` | `MIT OR Apache-2.0` | Transitive |
| [`gpt`](https://crates.io/crates/gpt/3.1.0) | `3.1.0` | `MIT` | Transitive |
| [`heck`](https://crates.io/crates/heck/0.5.0) | `0.5.0` | `MIT OR Apache-2.0` | Transitive |
| [`is_terminal_polyfill`](https://crates.io/crates/is_terminal_polyfill/1.70.2) | `1.70.2` | `MIT OR Apache-2.0` | Transitive |
| [`itoa`](https://crates.io/crates/itoa/1.0.19) | `1.0.19` | `MIT OR Apache-2.0` | Transitive |
| [`js-sys`](https://crates.io/crates/js-sys/0.3.107) | `0.3.107` | `MIT OR Apache-2.0` | Transitive |
| [`libc`](https://crates.io/crates/libc/0.2.192) | `0.2.192` | `MIT OR Apache-2.0` | Transitive |
| [`linked_list_allocator`](https://crates.io/crates/linked_list_allocator/0.10.6) | `0.10.6` | `Apache-2.0/MIT` | Direct |
| [`linux-raw-sys`](https://crates.io/crates/linux-raw-sys/0.12.1) | `0.12.1` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | Transitive |
| [`llvm-tools`](https://crates.io/crates/llvm-tools/0.1.1) | `0.1.1` | `MIT/Apache-2.0` | Transitive |
| [`lock_api`](https://crates.io/crates/lock_api/0.4.14) | `0.4.14` | `MIT OR Apache-2.0` | Transitive |
| [`log`](https://crates.io/crates/log/0.4.35) | `0.4.35` | `MIT OR Apache-2.0` | Transitive |
| [`mbrman`](https://crates.io/crates/mbrman/0.5.4) | `0.5.4` | `MIT OR Apache-2.0` | Transitive |
| [`memchr`](https://crates.io/crates/memchr/2.8.4) | `2.8.4` | `Unlicense OR MIT` | Transitive |
| [`once_cell`](https://crates.io/crates/once_cell/1.21.4) | `1.21.4` | `MIT OR Apache-2.0` | Transitive |
| [`once_cell_polyfill`](https://crates.io/crates/once_cell_polyfill/1.70.2) | `1.70.2` | `MIT OR Apache-2.0` | Transitive |
| [`pin-project-lite`](https://crates.io/crates/pin-project-lite/0.2.19) | `0.2.19` | `Apache-2.0 OR MIT` | Transitive |
| [`proc-macro2`](https://crates.io/crates/proc-macro2/1.0.107) | `1.0.107` | `MIT OR Apache-2.0` | Transitive |
| [`quote`](https://crates.io/crates/quote/1.0.47) | `1.0.47` | `MIT OR Apache-2.0` | Transitive |
| [`r-efi`](https://crates.io/crates/r-efi/7.2.0) | `7.2.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | Transitive |
| [`radium`](https://crates.io/crates/radium/0.7.0) | `0.7.0` | `MIT` | Transitive |
| [`rustix`](https://crates.io/crates/rustix/1.1.6) | `1.1.6` | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | Transitive |
| [`rustversion`](https://crates.io/crates/rustversion/1.0.23) | `1.0.23` | `MIT OR Apache-2.0` | Transitive |
| [`scopeguard`](https://crates.io/crates/scopeguard/1.2.0) | `1.2.0` | `MIT OR Apache-2.0` | Transitive |
| [`serde`](https://crates.io/crates/serde/1.0.230) | `1.0.230` | `MIT OR Apache-2.0` | Transitive |
| [`serde-big-array`](https://crates.io/crates/serde-big-array/0.5.1) | `0.5.1` | `MIT OR Apache-2.0` | Transitive |
| [`serde_core`](https://crates.io/crates/serde_core/1.0.230) | `1.0.230` | `MIT OR Apache-2.0` | Transitive |
| [`serde_derive`](https://crates.io/crates/serde_derive/1.0.230) | `1.0.230` | `MIT OR Apache-2.0` | Transitive |
| [`serde_json`](https://crates.io/crates/serde_json/1.0.157) | `1.0.157` | `MIT OR Apache-2.0` | Transitive |
| [`slab`](https://crates.io/crates/slab/0.4.12) | `0.4.12` | `MIT` | Transitive |
| [`spin`](https://crates.io/crates/spin/0.9.9) | `0.9.9` | `MIT` | Direct |
| [`spinning_top`](https://crates.io/crates/spinning_top/0.2.5) | `0.2.5` | `MIT/Apache-2.0` | Transitive |
| [`strsim`](https://crates.io/crates/strsim/0.11.1) | `0.11.1` | `MIT` | Transitive |
| [`syn`](https://crates.io/crates/syn/2.0.119) | `2.0.119` | `MIT OR Apache-2.0` | Transitive |
| [`syn`](https://crates.io/crates/syn/3.0.10) | `3.0.10` | `MIT OR Apache-2.0` | Transitive |
| [`tap`](https://crates.io/crates/tap/1.0.1) | `1.0.1` | `MIT` | Transitive |
| [`tempfile`](https://crates.io/crates/tempfile/3.27.0) | `3.27.0` | `MIT OR Apache-2.0` | Transitive |
| [`thiserror`](https://crates.io/crates/thiserror/1.0.69) | `1.0.69` | `MIT OR Apache-2.0` | Transitive |
| [`thiserror-impl`](https://crates.io/crates/thiserror-impl/1.0.69) | `1.0.69` | `MIT OR Apache-2.0` | Transitive |
| [`unicode-ident`](https://crates.io/crates/unicode-ident/1.0.27) | `1.0.27` | `(MIT OR Apache-2.0) AND Unicode-3.0` | Transitive |
| [`utf8parse`](https://crates.io/crates/utf8parse/0.2.2) | `0.2.2` | `Apache-2.0 OR MIT` | Transitive |
| [`uuid`](https://crates.io/crates/uuid/1.29.3) | `1.29.3` | `Apache-2.0 OR MIT` | Transitive |
| [`wasm-bindgen`](https://crates.io/crates/wasm-bindgen/0.2.130) | `0.2.130` | `MIT OR Apache-2.0` | Transitive |
| [`wasm-bindgen-macro`](https://crates.io/crates/wasm-bindgen-macro/0.2.130) | `0.2.130` | `MIT OR Apache-2.0` | Transitive |
| [`wasm-bindgen-macro-support`](https://crates.io/crates/wasm-bindgen-macro-support/0.2.130) | `0.2.130` | `MIT OR Apache-2.0` | Transitive |
| [`wasm-bindgen-shared`](https://crates.io/crates/wasm-bindgen-shared/0.2.130) | `0.2.130` | `MIT OR Apache-2.0` | Transitive |
| [`windows-link`](https://crates.io/crates/windows-link/0.2.1) | `0.2.1` | `MIT OR Apache-2.0` | Transitive |
| [`windows-link`](https://crates.io/crates/windows-link/0.101.0) | `0.101.0` | `MIT OR Apache-2.0` | Transitive |
| [`windows-sys`](https://crates.io/crates/windows-sys/0.61.2) | `0.61.2` | `MIT OR Apache-2.0` | Transitive |
| [`windows-sys`](https://crates.io/crates/windows-sys/0.101.0) | `0.101.0` | `MIT OR Apache-2.0` | Transitive |
| [`wyz`](https://crates.io/crates/wyz/0.5.1) | `0.5.1` | `MIT` | Transitive |
| [`zmij`](https://crates.io/crates/zmij/1.0.23) | `1.0.23` | `MIT` | Transitive |

## 3. License expression summary

| Published expression | Number of locked package versions | Audit interpretation |
| --- | ---: | --- |
| `MIT OR Apache-2.0` | 56 | See notes below. |
| `MIT` | 12 | See notes below. |
| `Apache-2.0 OR MIT` | 4 | See notes below. |
| `MIT/Apache-2.0` | 3 | See notes below. |
| `Unlicense OR MIT` | 2 | See notes below. |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 2 | See notes below. |
| `Apache-2.0/MIT` | 1 | See notes below. |
| `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | 1 | See notes below. |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 1 | See notes below. |

The expressions mostly provide permissive MIT and/or Apache-2.0 choices. The four package versions whose metadata uses slash notation (`bitflags 1.3.2`, `linked_list_allocator 0.10.6`, `llvm-tools 0.1.1`, and `spinning_top 0.2.5`) are legacy/non-canonical SPDX-style strings. Their published source listings include separate MIT and Apache license files, but the project should retain both notices and confirm the exact alternative-license wording from each package before relying on a selected option.

Additional details requiring attention:

- `unicode-ident 1.0.27` declares `(MIT OR Apache-2.0) AND Unicode-3.0`. The Unicode-3.0 condition is conjunctive; retain the package's `LICENSE-UNICODE` notice, not just the MIT or Apache text.
- `r-efi 7.2.0` declares `MIT OR Apache-2.0 OR LGPL-2.1-or-later`. Because the expression is OR, the metadata offers MIT and Apache alternatives; the LGPL option is not a mandatory LGPL condition. Preserve the selected license notice and record the selection.
- `linux-raw-sys 0.12.1` and `rustix 1.1.6` declare `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`. A permissive MIT/Apache alternative is available; retain applicable license texts and notices.
- `byteorder 1.5.1` and `memchr 2.8.4` declare `Unlicense OR MIT`. Retain the source package's license and attribution material and record the selected option.
- No package in the 82-entry metadata set declares a mandatory GPL/AGPL-only expression. This is a conclusion about declared registry metadata and its available OR options, not a complete audit of every source file inside all downloaded crate archives.

## 4. Direct dependency placement

| Direct dependency | Version | Used by | Declared license metadata |
| --- | --- | --- | --- |
| `bootloader` | 0.11.17 | `xtask` | MIT OR Apache-2.0 |
| `bootloader_api` | 0.11.17 | `kernel` | MIT OR Apache-2.0 |
| `linked_list_allocator` | 0.10.6 | `kernel` | Apache-2.0/MIT (legacy slash notation) |
| `spin` | 0.9.9 | `kernel` | MIT |
| `anyhow` | 1.0.105 | `xtask` | MIT OR Apache-2.0 |
| `clap` | 4.6.10 | `xtask` | MIT OR Apache-2.0 |

The `bootloader` crate is involved in creating bootable BIOS/UEFI images, so its third-party license and copyright notices must accompany any distribution that includes its bootloader code. `bootloader_api`, `linked_list_allocator`, and `spin` are direct kernel-side dependencies. `anyhow` and `clap` are direct build/test tool dependencies in `xtask`.

## 5. Shakilla-owned crate metadata gaps

The following eight manifests were inspected: root `Cargo.toml`, `kernel/Cargo.toml`, `crates/pe/Cargo.toml`, `crates/abi/Cargo.toml`, `crates/wincompat/kernel32/Cargo.toml`, `crates/wincompat/ntdll/Cargo.toml`, `xtask/Cargo.toml`, and `userland/Cargo.toml`.

None declares a `license` or `license-file` field. The six internal package manifests therefore do not currently advertise a machine-readable license choice in Cargo metadata. Do not add the new custom-license identifier while the custom license remains a draft. Once the final licensing model is approved, add a valid SPDX expression or an appropriate `license-file` to each publishable internal package and ensure the license file is included in package archives.

## 6. Automation and source distribution

- The repository has no `deny.toml` file in the inspected tree.
- The current CI workflow runs source hygiene, Clippy, BIOS boot tests, and UEFI boot tests, but no `cargo-deny` license check.
- Add `cargo-deny` (or equivalent SBOM/license policy enforcement) after the accepted license policy and exceptions are agreed. Review exceptions instead of allowing broad blanket ignores.
- Generate and archive an SPDX or CycloneDX SBOM for each release, including exact crate versions, checksums, source URLs, and declared license expressions.
- Include third-party license texts and notices in release archives, bootable image distribution materials, and source bundles where required.
- System tools such as Rust toolchains, MinGW-w64, QEMU, and OVMF are build/test prerequisites rather than crates.io lockfile entries. Audit their notices separately if any are redistributed or bundled with a Shakilla installer/image.

## 7. Required follow-up before licensing activation

- [ ] Review the exact published license files for every crate archive, not only crates.io metadata.
- [ ] Resolve the four legacy slash-notation package expressions and confirm their license alternatives and notices.
- [ ] Preserve the Unicode-3.0 notice for `unicode-ident`.
- [ ] Decide and document the chosen license option for multi-licensed dependencies.
- [ ] Add internal package license metadata only after the Shakilla license is legally finalized.
- [ ] Add automated dependency license checks to CI and inspect the resulting report.
- [ ] Generate a release SBOM and third-party notices bundle.
- [ ] Review external build tools and any firmware/software included in a distribution.

## 8. Sources and methodology

- Exact version metadata: crates.io version API, one request per `Cargo.lock` package version; package links are provided in the inventory table.
- Cargo manifest license semantics: [The Cargo Book — The `license` and `license-file` fields](https://doc.rust-lang.org/cargo/reference/manifest.html#the-license-and-license-file-fields).
- Lockfile semantics: [The Cargo Book — Cargo.toml vs Cargo.lock](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html).
- Automated license-policy limitations: [cargo-deny — licenses check](https://embarkstudios.github.io/cargo-deny/checks/licenses/index.html).

This is a repository and dependency metadata audit, not a legal opinion. Published license metadata is a useful index; it does not replace verification of the exact source archive, license files, notices, bundled assets, and actual distribution contents.
