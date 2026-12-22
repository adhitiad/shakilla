# Application Compatibility Workload Register

- Owner: Shakilla engineering
- Status: initial register; no third-party workload is currently marked Executed or Conformance-tested. Four default-app candidates are registered for TASK-22 (see below).
- Purpose: record which programs Shakilla has actually been proven to load and run, and the exact evidence supporting each claim.

This is an internal engineering evidence register. Being listed here does not mean an application is supported.

## Shakilla's product contract

Shakilla is the OS. Its Windows-compatible user-mode environment is one subsystem inside the OS. External Windows applications are workloads for measuring that subsystem and the underlying process, memory, filesystem, and device facilities.

Do not bundle external reference projects into the OS or treat their source code, Rust language, Windows build, successful compilation, or successful PE mapping as proof that they run on Shakilla.

## Evidence stages

| Stage | Meaning | Minimum evidence |
| --- | --- | --- |
| Reference only | Useful documentation, source, or engineering-method reference; not an executable target | Source/repository URL and reason for reference |
| Candidate | A specific executable or application component proposed for testing | Exact project/component identified; no runtime claim |
| Inspected | Binary and runtime requirements statically reviewed | Binary SHA-256, architecture, PE subsystem, import list, DLL dependencies, and required OS facilities |
| Loaded | Shakilla's loader accepted and mapped the exact binary | Guest-side loader result and mapping diagnostics; does not mean code ran |
| Executed | The guest entered and ran the exact binary through a defined scenario | Guest-side execution marker or captured output, expected exit/result, binary identity, test command, environment, and commit SHA |
| Conformance-tested | The defined compatibility scope passes its test matrix repeatedly | Success and failure cases, expected API behavior, repeatable run evidence, environment, and commit SHA |
| Blocked | Testing cannot proceed because a prerequisite is missing or a test fails | Exact blocker, failing evidence, and prerequisite needed to resume |

A stage is not inferred from the next lower stage. In particular, **Loaded is not Executed**, and **Executed is not automatically Conformance-tested**.

## Current workload entries

| Program / source | Type | Current stage | Decision and next step |
| --- | --- | --- | --- |
| `Apps/hello.exe` in this repository | Controlled Shakilla smoke-test + conformance PE (built by xtask from `userland/samples/hello.c`, `conformance.c`, `conformance_fs.c`) | Baseline fixture — executed and conformance-tested for the in-repo API scope; fresh CI verification required for a pushed commit | TASK-03 (2026-12-21) ran the BIOS and UEFI workflows on branch `task-03-windows-compatibility-contract`: all 20 required markers including `CONFORM_ALL_OK` (117 named conformance checks after the PR review iteration) and `WAIT_MULTI_OK`, QEMU exit code 33 on both firmwares; verified artifact SHA-256, build commands and logs recorded in the [TASK-03 task file](in-progress/TASK-03-windows-compatibility-contract.md) evidence section. Confirm the CI workflows for the pushed commit and retain serial logs, exit code, and commit SHA before reporting a current pass. |
| [HuhDept/WinRust](https://github.com/HuhDept/WinRust) (v0.8.8) | Windows shell replacement: taskbar, file manager, search, task manager, disk cleanup | Candidate — default-app candidate (role: shell) | Default-app candidate for TASK-22. The repo moved from `The-Rustceeans/WinRust`; do not use the full shell or installer as an early test. Identify one small, independently runnable binary, inspect imports and required OS facilities, then decide whether to promote it to Candidate. |
| [Storytold / Craft Anything](https://github.com/storytold/craft-anything) | Rust desktop application and CLI | Reference / unassessed candidate — also covered by the ArtCraft suite row below | Inspect the Windows-target binary and dependencies before selecting a workload. Desktop execution is blocked until the necessary windowing, graphics, input, and related APIs exist; do not assume the CLI is independent of host services. |
| [Storytold / craft-libs](https://github.com/storytold/craft-libs) | Shared Rust library workspace | Reference only | Use selected testing patterns for parser hardening; it is not a standalone application workload. |
| [Craft Wiki](https://craft.wiki/) | Product documentation | Reference only; not executable | Use only as a documentation-structure reference. |
| [ArtCraft Launcher](https://github.com/storytold/craft-launcher/releases/tag/v0.21.0) (v0.21.0) | Windows/macOS/Linux GUI installer and updater for the Craft suite (Rust) | Candidate — default-app candidate (role: launcher) | Default-app candidate for TASK-22. Static inspection (PE subsystem, import inventory, runtime dependencies) is required before any execution attempt; execution is blocked until the necessary windowing, graphics, input, file-I/O and process facilities exist. |
| [ArtCraft Crafting Apps](https://getartcraft.com/) (17 open-source Rust apps) | Creative/productivity suite: PhotoCraft, VectorCraft, FilmCraft, LightCraft, PdfCraft, EffectCraft, AniCraft, DesignCraft, FigCraft, TextureCraft, MaterialCraft, SoundCraft, WordCraft, DeckCraft, CADCraft, GridCraft, Craft Anything (macOS/Windows/Linux) | Candidate — default-app candidate (role: suite) | Default-app candidate for TASK-22. Register one specific binary per app (do not register the whole suite as if every binary has the same requirements). Early-alpha apps (Craft Anything) and GUI-heavy apps are blocked until windowing/graphics/input exist; do not assume the suite is independently runnable. |
| [RSCode](https://github.com/rokartur/rscode) (v1.151.0.4; VS Code 1.151.0 port, GPUI) | Windows GUI code editor (Rust) | Candidate — default-app candidate (role: editor) | Default-app candidate for TASK-22. Upstream Windows support is manually gated (CI paused); static inspection of the PE subsystem and the VS Code runtime dependencies is required before any execution attempt; execution is blocked until windowing/input and file-I/O facilities exist. |

No third-party row above is marked Loaded, Executed, or Conformance-tested. This is intentional until guest-side evidence exists.

## Required record for every execution attempt

- [ ] Upstream project URL, release/version, and source commit.
- [ ] Exact executable path, file size, and SHA-256 hash.
- [ ] Target architecture and PE subsystem.
- [ ] Complete import inventory, required DLLs, and dynamically resolved APIs where known.
- [ ] Required OS facilities and known unsupported dependencies.
- [ ] Shakilla commit SHA and exact build/test commands.
- [ ] QEMU version or physical-machine details; BIOS or UEFI firmware selection.
- [ ] Test scenario, expected behavior, expected exit status, and negative cases.
- [ ] Guest serial output, debug markers, test artifacts, and final classification.
- [ ] Repeat count and result consistency for Conformance-tested entries.

## Promotion rules

1. Select a specific executable component; do not register an entire repository as though every binary has the same requirements.
2. Inspect imports and runtime dependencies before attempting execution. Reject or defer workloads that require unsupported facilities.
3. Start with small, deterministic console applications that exercise a clearly bounded API surface.
4. Add GUI, installer, shell, networking, storage-heavy, and device-dependent applications only after their prerequisites have independent end-to-end tests.
5. Record failures as Blocked or failed attempts. Do not remove failing workloads to make a compatibility report appear healthier.
6. Do not make a general Windows compatibility claim from one application. Publish only the exact application and behavior scope that has passed.

## Related engineering tasks

- [TASK-03 — Windows Compatibility Contract](in-progress/TASK-03-windows-compatibility-contract.md)
- [TASK-04 — PE Loader Hardening](in-progress/TASK-04-pe-loader-hardening.md)
- [TASK-12 — Project Status and Evidence Dashboard](in-progress/TASK-12-project-status-and-evidence-dashboard.md)
- [TASK-22 — Default Apps](in-progress/TASK-22-default-apps.md)
- [TASK-32 — WinRust & RSCode Integration](in-progress/TASK-32-winrust-rscode-integration.md)
- [External Reference Review](audit/2026-12-21-external-reference-review.md)
