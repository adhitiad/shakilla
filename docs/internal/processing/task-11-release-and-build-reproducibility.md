# TASK-11 Design Note — Release and Build Reproducibility

- Task: [TASK-11](../in-progress/TASK-11-release-and-build-reproducibility.md)
- Audit finding: A-11
- Branch: `task-11-release-and-build-reproducibility`
- Status: implemented in this branch; the disposable-tag workflow run needs GitHub.

## Current state before this change

`.github/workflows/release.yml` already built and staged a release bundle on `v*`
tags, but it did not:

- run Clippy as a release gate (only `xtask lint` and the BIOS/UEFI boot tests),
- record commit, toolchain, target, QEMU/OVMF or runner metadata,
- verify the generated `SHA256SUMS` after writing it,
- publish atomically (a failed asset upload could leave a partial release),
- derive release notes from verified, curated text (`gh --generate-notes` used
  raw commit titles),
- document which build inputs are not reproducible.

`docs/internal/versioning.md` already defines the `vMAJOR.MINOR.PATCH[-PRERELEASE]`
policy; `docs/internal/release-checklist.md` already lists the manual gates.

## Decisions

1. **Provenance and integrity now; no bit-for-bit claim.** Rebuilds are not
   byte-identical today (PE `TimeDateStamp`, floating nightly toolchain, Ubuntu
   package versions). The release bundle therefore carries a `MANIFEST.txt` with
   the exact inputs and `SHA256SUMS`, and the docs state the limitation instead
   of claiming reproducibility. Recorded in
   [reproducibility.md](../reproducibility.md).

2. **One gated job, publish last.** Lint, Clippy, BIOS boot test and UEFI
   boot test run before any bundle is staged. A failure in any gate stops the
   job before a release exists. Clippy is not run with `-D warnings` yet: the
   kernel currently emits pre-existing warnings on `main` and the nightly
   toolchain floats, so denying warnings would make the gate depend on the
   nightly date. This is recorded as debt in the reproducibility note.

3. **Draft release, verified upload, then publish.** The workflow creates a
   draft GitHub release, uploads every asset into it, and only then flips it to
   published. A failure leaves an invisible draft (deleted on the next run), not
   a partial public release.

4. **Curated release notes.** The notes are the `CHANGELOG.md` section whose
   heading matches the tag exactly. A tag without a changelog section fails the
   workflow, so notes can only describe behaviour that was written down and
   verified. Generated commit titles are no longer used.

5. **Manifest content.** `MANIFEST.txt` records: version label, source commit
   and ref, workflow run URL, runner image, `rustc`/`cargo` versions and host,
   the full `rust-toolchain.toml`, target triples, QEMU and OVMF versions,
   `cargo-about` version, and the build/test commands (all `--locked`).
   It deliberately does not list artifact hashes: `SHA256SUMS` covers those, and
   listing them in both files would be circular.

6. **Deterministic archive metadata.** The `.tar.gz` is created with sorted
   entries, zeroed mtime/owner/group, so the archive bytes depend only on the
   file bytes. The file bytes themselves are still not reproducible (decision 1).

## Files touched

| File | Change |
| --- | --- |
| `.github/workflows/release.yml` | Clippy gates, manifest, checksum verification, draft-then-publish, changelog notes, deterministic tar |
| `docs/internal/versioning.md` | Release artifact names and supported platforms |
| `docs/internal/release-checklist.md` | Points at the automated gates and the reproducibility limits |
| `docs/internal/reproducibility.md` | New: deterministic vs non-deterministic inputs, how to identify a build, path to reproducibility |
| `docs/internal/README.md` | Index entry for the reproducibility note |
| `docs/internal/in-progress/TASK-11-...md` | Checklist and evidence |
| `docs/internal/in-progress/README.md` | Task status |
| `CHANGELOG.md` | Unreleased entry |

## Verification plan

Local (this environment):

- `cargo run -p xtask -- lint`
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` (0 warnings)
- Clippy for kernel, `shakilla-pe`/`shakilla-abi`, and the Windows DLLs
- `cargo run -p xtask -- test` and `--firmware uefi` (exit code 33 + markers)
- Rehearse the staging/publish shell logic locally in WSL with a fake `dist`:
  manifest generation, `sha256sum -c`, tar metadata, changelog extraction.

CI-only (cannot be proven locally):

- A real release workflow run on a disposable prerelease tag
  (`v0.0.1-alpha`) to prove the draft/publish path end to end. Recorded as
  pending evidence in the task file until a GitHub run exists.

## Risks and limits

- The workflow YAML is only syntax-checked locally; GitHub expression
  evaluation and `gh` behaviour are proven only by the disposable-tag run.
- Pinning the toolchain to a nightly date, the runner image and the Ubuntu
  packages would be required before any reproducibility claim; that is future
  work, not part of this task.
- `cargo-about` is installed unpinned in the workflow; its version is recorded
  in the manifest instead of guessed here.
