# Internal Audit

This directory stores evidence-based repository audits. Audit findings are observations, not implementation claims. Each finding must identify its evidence, impact, confidence, and recommended action.

## Audit records

- [2026-12-21 Repository Baseline Audit](2026-12-21-repository-baseline.md) — initial architecture, documentation, verification, compatibility, and security review.
- [2026-12-21 External Reference Review](2026-12-21-external-reference-review.md) — evaluates WinRust, Storytold/ArtCraft, and Craft Wiki; classifies relevance and maps the references to TASK-03, TASK-04, and TASK-12.
- [2026-12-21 Scheduler, Memory, Driver and CPU Acceleration Gaps](2026-12-21-scheduler-memory-driver-acceleration-gaps.md) — records current baseline limits and links TASK-13 through TASK-16.
- [2026-12-21 Adaptive Performance Architecture Gap Audit](2026-12-21-adaptive-performance-architecture-audit.md) — maps the current scheduler, VM, storage, graphics and compute baseline to TASK-17 through TASK-21, including subsystem ownership and adaptive-policy safety constraints.
- [2026-12-21 TASK-02 Documentation Verification Findings](2026-12-21-task02-documentation-verification.md) — local BIOS/UEFI verification run behind the TASK-02 documentation repair: unverified TLS callbacks, unverified multi-handle waits, dormant child-process path, and the corrected documentation inventory.
- [2026-12-21 TASK-03 Compatibility Audit](2026-12-21-task03-compatibility-audit.md) — per-row audit of the compatibility matrix against the implementation; confirms and fixes eight defects (including the syscall RAX-return-convention bug behind V-02 and a user-triggerable TLS panic); adds the 106-check conformance suite and its BIOS/UEFI evidence.
- [2026-12-21 TASK-05 Syscall Boundary and User-Memory Safety Audit](2026-12-21-task05-syscall-boundary-audit.md) — audits all 29 syscall dispatch arms: fixes unchecked registry buffer reads, 32-bit stack-argument decoding (which silently broke console/file I/O after deep stack usage and hid behind the non-required `STDIN_OK` marker), unbounded per-process resources, weak VEH handler validation, failure-path state leaks and a missing handle-ownership check; adds boundary negative tests to the conformance suite and restores the verified `STDIN_OK` scenario.
- [2026-12-21 Rights Holder and Code Provenance Audit](2026-12-21-rights-holder-provenance-audit.md) — proposed Licensor Adhitia Dwima, repository evidence, ownership gaps, third-party review, and license-activation gates.
- [2026-12-21 Source Code Ownership Audit](2026-12-21-source-code-ownership-audit.md) — Git history, source-file scan, ownership gaps, and activation decision.
- [2026-12-21 Rust Dependency License Inventory](2026-12-21-rust-dependency-license-inventory.md) — exact third-party Cargo.lock crate versions and declared license metadata.
- [2026-12-21 License and Dependency Compliance Audit](2026-12-21-license-compliance-audit.md) — recursive `cargo deny`/`cargo audit` results, copyleft check, module-hierarchy audit, CLA status, dual-licensing readiness, and the license/CLA enforcement gates added.
- [2026-12-22 Codebase Review](2026-12-22-codebase-review.md) — whole-repository health review: verification baseline, the VEH `Outcome::Frame` correctness bug found and fixed (a prior commit had claimed it without applying it), a safe cosmetic-hygiene pass, and a full compiler-warning triage that classifies the ~257 USB warnings as intentional TASK-09/15 scaffolding rather than defects.
- [2026-12-22 K1/K2/K3 Wait and Lifecycle Fixes](2026-12-22-k1-k2-k3-wait-lifecycle-fixes.md) — design note, root causes and verification for the K-fix batch: two-pass `wake_handle` (blocking multi-object wakes), NT timeout convention (negative relative / zero poll / positive absolute), and the child-process lifecycle (per-process termination, waitable process handles, `NtTerminateProcessEx` stub, `PROCESS_INFORMATION`, dispatcher `CURRENT_PROCESS_INDEX` persistence); BIOS + UEFI green with the new `CHILD_OK` marker.
- [2026-12-23 TASK-10 Memory-Management Invariants](2026-12-23-task10-memory-invariants.md) — frame rejection/ownership counters, partial-map rollback, shared-kernel-map guards, teardown root clearing, boot `MEM_SELFTEST_OK` self-test, `[mem]` snapshots, user-mode `MEM_STRESS_OK` stress checks and the measured TASK-14 baseline; BIOS + UEFI green with exit code 33.
- [Source provenance register](source-provenance-register.csv) — file-level provenance register for all Rust and C source files in the reviewed snapshot.

## Audit rules

- Record the branch and commit SHA inspected.
- Distinguish confirmed defects from risks and unverified hypotheses.
- Link findings to task files under [in-progress](../in-progress/README.md).
- Update the audit only after a new verification run; do not mark work complete based on code presence or compilation alone.
- Keep sensitive data, credentials, and private environment details out of audit records.
