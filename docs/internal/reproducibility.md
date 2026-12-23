# Build Reproducibility

Status (2026-12-23): the release bundle is **traceable and integrity-checked,
but not bit-for-bit reproducible**. This note records what is deterministic,
what is not, and how a build is identified until reproducibility is proven.
No document or release note may claim bit-for-bit reproducibility before it is
demonstrated.

## How to identify a build

A build is identified by its bundle, never by "I rebuilt it and it matched":

- `MANIFEST.txt` records the source commit and ref, the workflow run, the
  runner image, `rustc`/`cargo` versions and host, installed targets, the
  `Cargo.lock` hash, `cargo-about`, QEMU and OVMF versions, the build/test
  commands and a copy of `rust-toolchain.toml`.
- `SHA256SUMS` lists the SHA-256 of every shipped file. The release workflow
  verifies it (`sha256sum -c`) before publishing.
- The release is published only after `xtask lint`, Clippy, and BIOS and UEFI
  boot tests of the release images pass. The workflow builds once and boots the
  built files with `--no-build`, so the staged artifacts are the tested ones.

## Deterministic inputs

| Input | How it is controlled |
| --- | --- |
| Source | Exact git commit, recorded in the manifest |
| Dependencies | `Cargo.lock` + `--locked`; the lock hash is recorded |
| Toolchain channel/components/targets | `rust-toolchain.toml`, copied into the manifest |
| Build and test commands | Produced by `xtask`, recorded in the manifest |
| Archive metadata | `tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner`; the tarball bytes depend only on the file bytes |

## Non-reproducible inputs

| Input | Why two builds can differ |
| --- | --- |
| Rust nightly | The channel floats; a newer nightly changes code generation |
| PE timestamps | The linker stamps `TimeDateStamp` (and debug data) into every `.dll`/`.exe` |
| QEMU and OVMF | Installed from the floating Ubuntu archive |
| Ubuntu runner image | `ubuntu-latest` moves over time |
| MinGW gcc/dlltool | Ubuntu package version used to build the C samples |
| `cargo-about` | Installed unpinned in the workflow; the version is recorded, not pinned |
| Build directory | The absolute path can appear in debug information |

Consequence: two builds of the same commit can differ in bytes. The manifest
and checksums identify the exact artifacts that were tested; they do not prove
that a rebuild equals them.

Known debt: after TASK-09/TASK-10 merged, `cargo check` on the kernel is
warning-free, but Clippy still reports style lints (kernel 50, Windows DLLs 69,
mostly missing `# Safety` docs). The release workflow therefore runs Clippy
without `-D warnings` for now; denying warnings becomes safe once that debt is
zero and the nightly is pinned.

## Path to reproducibility

1. Pin the nightly toolchain to a date and the runner image to a container
   digest, and pin the Ubuntu packages (QEMU, OVMF, MinGW).
2. Normalize PE timestamps and set `SOURCE_DATE_EPOCH` for every tool that
   embeds time.
3. Rebuild twice from a clean checkout and compare `sha256sum` of every file;
   only then claim reproducibility.
4. After the inputs are deterministic, add an SBOM and provenance attestation
   (the TASK-11 scope item).
