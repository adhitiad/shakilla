# TASK-11 — Release and Build Reproducibility

- Priority: P2
- Status: In progress — release workflow hardened and verified locally; a disposable prerelease-tag run on GitHub is still pending
- Audit: A-11
- Depends on: TASK-01, TASK-02
- Design note: [processing/task-11-release-and-build-reproducibility.md](../processing/task-11-release-and-build-reproducibility.md)
- Branch: `task-11-release-and-build-reproducibility`

## Objective
Create a release process that publishes only tested artifacts with traceable source and build metadata.

## Scope
- Define versioning and tag policy; do not invent a stable version before the project declares one.
- Require clean lint, Clippy, BIOS and UEFI tests before release publication.
- Package boot images and userland artifacts with checksums and a manifest.
- Record commit SHA, Rust toolchain, target triples, QEMU/firmware versions, and build parameters.
- Consider SBOM and provenance after deterministic build inputs are established.

## Checklist
- [x] Document version and tag policy.
- [x] Define release artifact names and supported platforms.
- [x] Add artifact manifest with source commit and toolchain details.
- [x] Generate SHA-256 checksums and verify them in CI.
- [x] Gate release on lint, Clippy, BIOS, and UEFI success.
- [x] Ensure failed release workflows do not publish partial artifacts.
- [ ] Test release workflow on a disposable prerelease tag.
- [x] Document reproducibility limits and non-reproducible inputs.
- [x] Publish release notes only for verified behavior.

## Evidence

- Version/tag policy and artifact naming: `docs/internal/versioning.md`; the
  release gates are mirrored in `docs/internal/release-checklist.md`.
- Release workflow (`.github/workflows/release.yml`): Clippy gates, release-mode
  BIOS + UEFI boot tests, `MANIFEST.txt` provenance, verified `SHA256SUMS`,
  deterministic tar metadata, draft-then-publish, and notes from the exact
  `CHANGELOG.md` section.
- `xtask test` gained `--release`, so the workflow boots the images it ships.
- Local verification (Windows host, WSL Ubuntu QEMU path, 2026-12-23):
  - `cargo run -p xtask -- lint`: 129 source files OK.
  - `cargo check -p shakilla-kernel --target x86_64-unknown-none`: exit 0.
  - Clippy sets (kernel, `shakilla-pe`/`shakilla-abi`, `ntdll`/`kernel32`):
    exit 0.
  - `cargo run -p xtask -- test --firmware bios --release`: all markers present
    (including `USER_EXIT_OK`, `STDIN_OK`), QEMU exit code 33.
  - `cargo run -p xtask -- test --firmware uefi --release`: all markers present,
    QEMU exit code 33.
  - Default (debug) path regression: `cargo run -p xtask -- test` exits 0 with
    QEMU exit code 33.
  - Workflow YAML parses; the staging/publishing shell was rehearsed locally
    with stubbed tools: manifest fields, `sha256sum -c`, byte-identical tar
    across two runs, draft → upload → publish ordering, refusal to rerun over a
    published release, and refusal to publish a tag without a changelog section.
- Known debt: `main` emits pre-existing warnings (kernel check 252, kernel
  Clippy 300, ntdll Clippy 33), so Clippy is not yet run with `-D warnings` in
  the release gate; the floating nightly is recorded in
  `docs/internal/reproducibility.md`.
- Pending: a real release-workflow run on a disposable prerelease tag
  (`v0.0.1-alpha`) to prove the GitHub draft/publish path end to end. This
  cannot be executed locally.

## Acceptance criteria
A release cannot publish unless all required checks pass; artifacts are checksummed and linked to an exact source commit and toolchain.

## Out of scope
Claiming bit-for-bit reproducible builds before demonstrating them.
