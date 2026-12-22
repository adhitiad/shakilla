# TASK-40 — Package Repository System

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-30 (package manager), TASK-34 (networking), TASK-38 (network monitoring)

## Objective

Define and implement Shakilla's package repository system — centralized package indexes, dependency metadata, and secure package delivery mechanism similar to Linux repositories (AUR, Ubuntu PPAs, Debian repos). No claim of repository parity until executable evidence demonstrates core features.

## Scope

- Package index server (HTTP/HTTPS based)
- GPG signature verification for package integrity
- Dependency resolution with version constraints
- Repository metadata format (Packages.gz equivalent)
- Package update checking and delta support
- Mirror selection and failover
- Local repository cache
- Integration with Windows-compatible APIs for network operations
- Support for multiple repository sources

## Checklist

- [ ] Design the package repository format
- [ ] Design GPG signature verification workflow
- [ ] Implement package index server protocol
- [ ] Implement repository metadata parsing
- [ ] Design dependency resolution algorithm
- [ ] Implement delta update mechanism
- [ ] Build repository browser UI as PE executable
- [ ] Test package downloads in QEMU environment
- [ ] Test signature verification with test packages
- [ ] Test repository failover/mirroring
- [ ] Run repository tests with REPO_OK markers
- [ ] Update API reference with repository documentation
- [ ] Update package manager docs (TASK-30) with repository integration

## Acceptance criteria

The repository system can host package indexes, verify signatures, resolve dependencies, and deliver packages through HTTP/HTTPS. No claim of "package repository system" is made until working executables demonstrate the features.

## Out of scope

Full AUR compatibility, PPAs, package signing infrastructure, CDN distribution, and general "repository system" claims without working executables.