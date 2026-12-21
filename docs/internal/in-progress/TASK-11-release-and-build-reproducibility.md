# TASK-11 — Release and Build Reproducibility

- Priority: P2
- Status: Not started
- Audit: A-11
- Depends on: TASK-01, TASK-02

## Objective
Create a release process that publishes only tested artifacts with traceable source and build metadata.

## Scope
- Define versioning and tag policy; do not invent a stable version before the project declares one.
- Require clean lint, Clippy, BIOS and UEFI tests before release publication.
- Package boot images and userland artifacts with checksums and a manifest.
- Record commit SHA, Rust toolchain, target triples, QEMU/firmware versions, and build parameters.
- Consider SBOM and provenance after deterministic build inputs are established.

## Checklist
- [ ] Document version and tag policy.
- [ ] Define release artifact names and supported platforms.
- [ ] Add artifact manifest with source commit and toolchain details.
- [ ] Generate SHA-256 checksums and verify them in CI.
- [ ] Gate release on lint, Clippy, BIOS, and UEFI success.
- [ ] Ensure failed release workflows do not publish partial artifacts.
- [ ] Test release workflow on a disposable prerelease tag.
- [ ] Document reproducibility limits and non-reproducible inputs.
- [ ] Publish release notes only for verified behavior.

## Acceptance criteria
A release cannot publish unless all required checks pass; artifacts are checksummed and linked to an exact source commit and toolchain.

## Out of scope
Claiming bit-for-bit reproducible builds before demonstrating them.
