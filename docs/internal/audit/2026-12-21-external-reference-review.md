# External Reference Review — Shakilla

- Review date: 2026-12-21
- Repository: `adhitiad/shakilla`
- Branch reviewed: `main`
- Purpose: classify the three externally supplied references and identify where they can inform Shakilla's engineering work.
- Review type: read-only reference review. No third-party code, dependency, or implementation was added to Shakilla.

## Executive conclusion

These references are not three operating-system or kernel implementations. They belong to different categories:

1. **The-Rustceeans/WinRust** is a Rust application that replaces parts of the Windows desktop shell while running on Windows. It is useful as a source of real-world Windows user-mode API and application-structure examples, but its full installer and shell are not a reasonable near-term Shakilla compatibility target.
2. **Storytold / ArtCraft** is an organization publishing Rust applications and libraries. Selected repositories are useful as process and parser-testing references, not as kernel architecture references.
3. **Craft Wiki** documents the ArtCraft/Craft application family. It is a documentation-organization reference, not an OS-development or Windows-kernel specification.

Do not infer that Shakilla can run these products merely because they are written in Rust or produce Windows executables. Rust language choice does not remove their operating-system API, GUI, filesystem, registry, and runtime dependencies.

## Reference assessment

### 1. The-Rustceeans/WinRust

- Repository: https://github.com/The-Rustceeans/WinRust
- Classification: Windows user-mode desktop application / shell replacement.
- Observed scope: a Rust workspace containing a Windows shell/taskbar, file manager, search, task-management and related utility components, plus an installer/plugin system.
- Potential value to Shakilla:
  - Use the source tree and PE import tables to identify real Windows API usage patterns.
  - Select small, independently runnable command-line or helper binaries only after statically inventorying their imports and runtime requirements.
  - Use its workspace separation, per-component tests, and install/uninstall/rollback design as examples for user-mode application engineering where relevant.
- Limitations:
  - This is not a standalone OS, NT kernel, or a proof of Windows compatibility.
  - The complete shell depends on a running Windows desktop environment and system facilities that Shakilla does not currently claim to provide.
  - Its installer and system-changing behavior must not be treated as a safe or meaningful first compatibility test.
- Shakilla decision: **reference only**. Do not add the complete WinRust installer or shell to the compatibility test gate. Reconsider only individual binaries after import/API profiling and after the required subsystems are implemented and tested.

### 2. Storytold / ArtCraft

- Organization: https://github.com/storytold
- Representative repository: https://github.com/storytold/craft-anything
- Shared Rust libraries: https://github.com/storytold/craft-libs
- Classification: Rust application and library ecosystem.
- Potential value to Shakilla:
  - Craft Anything describes an evidence-led inspection/build/check workflow and records evidence with confidence, coverage, and limitations. This is a possible process reference for TASK-12's evidence reporting; it is not a substitute for kernel tests.
  - The craft-libs workspace separates reusable format and application libraries. Its documented testkit includes hostile-input testing patterns such as truncated inputs and seeded damaged fixtures. These patterns are relevant to considering parser tests for TASK-04.
  - Study bounded parsing, explicit resource limits, structured errors, and adversarial fixtures as design patterns. Verify each pattern in the actual source before adopting it.
- Limitations:
  - The organization focuses on creative applications and supporting libraries, not an OS kernel or NT compatibility layer.
  - Its crates are not automatically suitable for `no_std`, a freestanding kernel, or Shakilla's dependency and licensing constraints.
- Shakilla decision: **selective engineering-method reference**. No direct dependency adoption and no code copying are implied.

### 3. Craft Wiki

- Website: https://craft.wiki/
- Classification: application documentation for the Craft/ArtCraft ecosystem.
- Observed content: app-specific overviews, getting-started material, install/update guidance, workflows, file-format references, automation guidance, and troubleshooting.
- Potential value to Shakilla:
  - Use its information architecture as an example when improving future public documentation: separate setup, supported capabilities, workflows, formats, and troubleshooting.
  - Keep user-facing guides distinct from internal implementation notes and from the tested API compatibility matrix.
- Limitations:
  - It is not the OSDev Wiki and is not a technical reference for x86_64 boot, paging, interrupts, PE/NT semantics, or hardware drivers.
- Shakilla decision: **documentation-structure reference only**.

## Mapping to existing Shakilla work

| Shakilla area | Reference | Permitted use | Explicit boundary |
| --- | --- | --- | --- |
| TASK-03 — Windows compatibility contract | WinRust | Inspect PE imports and Windows API dependencies of selected small binaries | Do not claim the full shell or installer is supported |
| TASK-04 — PE loader hardening | craft-libs / craft-testkit | Consider bounded-parser and hostile-fixture testing patterns | Do not assume its parsers or crates can be used in a freestanding kernel |
| TASK-12 — status and evidence dashboard | Craft Anything | Consider recording evidence, confidence, coverage, and limitations | Evidence must still come from Shakilla's own tests and CI |
| Future public documentation | Craft Wiki | Consider the separation of guides, workflows, formats, and troubleshooting | Do not treat it as an OS technical specification |

## Required safeguards

- [ ] Keep these links in the external-reference category; do not list them as Shakilla dependencies.
- [ ] Verify source code, license, target support, and dependency tree before considering any code or crate reuse.
- [ ] Profile PE imports and runtime dependencies before selecting any third-party Windows executable as a test workload.
- [ ] Keep the full WinRust installer/shell out of the required test suite until Shakilla has the prerequisite Windows user-mode and desktop facilities.
- [ ] Link every compatibility result to a reproducible Shakilla test and commit SHA.
- [ ] Do not convert benchmark claims from external projects into Shakilla performance claims.

## Runtime validation outcome

None of the three supplied references is demonstrated by this review to execute on Shakilla. WinRust and selected ArtCraft binaries remain unassessed application candidates; Craft Wiki is documentation and is not an executable workload. The in-repository `Apps/hello.exe` is the controlled baseline fixture, but its current pass/fail state must be taken from the latest completed CI run and its guest serial evidence.

The authoritative classification and evidence fields are maintained in the [Application Compatibility Workload Register](../application-compatibility-workloads.md).

## Review outcome

No new implementation task is created by this review. The references refine the investigation approach for TASK-03, TASK-04, and TASK-12; they do not establish new Shakilla capabilities or prove any existing subsystem works.
