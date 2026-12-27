# Release Checklist

Run before opening or merging a release PR and before tagging a version. Every
item maps to the PR merge gate in `.agents/rules/08-pr-merge-gate.md`.

## 1. Compile and lint

- [ ] `cargo run -p xtask -- lint` — 500-line limit, hygiene, no
      `unwrap()`/`expect()` in kernel/PE/compatibility code; exit 0.
- [ ] `cargo check -p shakilla-kernel --target x86_64-unknown-none` — clean.
- [ ] `cargo clippy -p shakilla-kernel --target x86_64-unknown-none` and the
      other workspace Clippy sets from CI pass with no errors. Warning debt is
      tracked separately; the release workflow does not deny warnings while
      the toolchain floats (see [reproducibility.md](reproducibility.md)).
- [ ] `cargo clippy -p shakilla-pe` — clean.
- [ ] `cargo run -p xtask -- build` — userland DLLs, `hello.exe`, initramfs,
      kernel, BIOS and UEFI images all built.

## 2. Binary and relocation evidence

For every touched PE image (`.exe`, `.dll`):

- [ ] `llvm-readobj --file-headers --sections --relocations <image>` shows
      DOS `MZ`, NT `PE\0\0`, the section table and an import directory.
- [ ] The base-relocation table (Data Directory 6) is valid, or the change
      explicitly notes the image loads at its preferred base with no
      relocation table.

## 3. QEMU boot verification

- [ ] `cargo run -p xtask -- test` — serial markers present and QEMU exit
      code 33.
- [ ] `cargo run -p xtask -- test --firmware uefi` — same result under UEFI
      (required for boot, memory-layout and loader changes).
- [ ] For a release: `cargo run -p xtask -- build --release`, then
      `cargo run -p xtask -- test --release --no-build` and
      `cargo run -p xtask -- test --firmware uefi --release --no-build`.
      `--no-build` boots the files just built, i.e. exactly what the bundle
      ships.
- [ ] No kernel panic, exception dump or page fault in the serial log.

## 4. Size and macro review (when relevant)

- [ ] `cargo bloat --release -p shakilla-kernel` reviewed for unexpected
      growth from new libraries.
- [ ] `cargo expand` checked when new macros or `#[no_mangle]` exports are
      introduced, to confirm no name mangling or layout change.

## 5. Documentation and release notes

- [ ] [CHANGELOG.md](../../CHANGELOG.md) updated under `[Unreleased]` (or the
      new version).
- [ ] Public docs updated: [README.md](../../README.md),
      [docs/public/architecture-overview.md](../public/architecture-overview.md),
      [docs/public/api-reference.md](../public/api-reference.md),
      [docs/public/getting-started.md](../public/getting-started.md).
- [ ] Internal docs updated: [roadmap.md](roadmap.md), affected ADRs in
      [adr/](adr/), subsystem notes in [subsystems/](subsystems/).
- [ ] Task moved to [done/README.md](done/README.md) with its evidence.

## 6. License and third-party compliance

Maps to `.agents/rules/09-license-audit.md` and
`.agents/rules/10-license-retroactivity.md`.

- [ ] `cargo deny check` passes (licenses, bans, advisories, sources) on the
      full recursive dependency graph; no copyleft (GPL/AGPL/LGPL) dependency
      and no unlisted license.
- [ ] `cargo audit` run; any warning (for example an unmaintained crate) is
      triaged and recorded, not ignored silently.
- [ ] `THIRD-PARTY-NOTICES.md` regenerated from the current `Cargo.lock` and
      byte-identical to it; the CI `license-audit` job fails on drift.
- [ ] The release bundle contains `THIRD-PARTY-NOTICES.md` with third-party
      copyright/license notices **without modification** (the release workflow
      generates and bundles it).
- [ ] Core subsystems (`crates/abi`, `crates/pe`, kernel core,
      `crates/wincompat/*`) carry no incompatible dependency.
- [ ] CLA verified for every contributor in the release; no unverified author is
      merged.
- [ ] Commercial licensing is **not** offered while `COMMERCIAL_LICENSE.md` and
      `LICENSE` (SCSL) are drafts. Only the effective open-source license
      (`LICENSE-MIT-LEGACY`) is asserted, and no published license is narrowed
      retroactively.

## 7. Version and tag naming

Maps to [versioning.md](versioning.md).

- [ ] The version follows `vMAJOR.MINOR.PATCH[-PRERELEASE]`, where `MAJOR` is a
      major release, `MINOR` a minor release, `PATCH` bug fixes / the starting
      point, and `PRERELEASE` is `alpha`, `beta`, `rc` or none.
- [ ] The git tag is `v<version>` (for example `v0.0.1-alpha`) and matches the
      `CHANGELOG.md` heading and the crate `version` fields exactly.
- [ ] No version or tag is reused, backdated, or applied retroactively to an
      earlier release.

- [ ] Version/tag created only after all boxes above are checked.

## 8. Automated release workflow

`.github/workflows/release.yml` enforces the releasable part of this checklist
for `v*` tags (and can be rehearsed with `workflow_dispatch` without
publishing):

- [ ] Lint, Clippy, and release-mode BIOS + UEFI boot tests pass before
      anything is staged.
- [ ] The bundle carries `MANIFEST.txt` (source commit, toolchain, targets,
      QEMU/OVMF, build parameters) and `SHA256SUMS`; the checksums are verified
      before publishing.
- [ ] Release notes are the `CHANGELOG.md` section for the exact tag; a tag
      without one fails the workflow.
- [ ] Publishing goes through a draft release: assets are uploaded into the
      draft and the release is made public only afterwards. A failure leaves no
      partial public release.
- [ ] Reproducibility limits are recorded in
      [reproducibility.md](reproducibility.md); no release claims bit-for-bit
      reproducibility.
- [ ] Release artifacts are signed (cosign/minisign/GPG) and provenance/attestation is published; SHA256SUMS alone is not a signature.
- [ ] The workflow has been exercised on a disposable prerelease tag before the
      first real release.
