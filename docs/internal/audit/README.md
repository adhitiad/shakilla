# Internal Audit

This directory stores evidence-based repository audits. Audit findings are observations, not implementation claims. Each finding must identify its evidence, impact, confidence, and recommended action.

## Audit records

- [2026-12-21 Repository Baseline Audit](2026-12-21-repository-baseline.md) — initial architecture, documentation, verification, compatibility, and security review.
- [2026-12-21 External Reference Review](2026-12-21-external-reference-review.md) — evaluates WinRust, Storytold/ArtCraft, and Craft Wiki; classifies relevance and maps the references to TASK-03, TASK-04, and TASK-12.
- [2026-12-21 Scheduler, Memory, Driver and CPU Acceleration Gaps](2026-12-21-scheduler-memory-driver-acceleration-gaps.md) — records current baseline limits and links TASK-13 through TASK-16.
- [2026-12-21 Adaptive Performance Architecture Gap Audit](2026-12-21-adaptive-performance-architecture-audit.md) — maps the current scheduler, VM, storage, graphics and compute baseline to TASK-17 through TASK-21, including subsystem ownership and adaptive-policy safety constraints.

## Audit rules

- Record the branch and commit SHA inspected.
- Distinguish confirmed defects from risks and unverified hypotheses.
- Link findings to task files under [in-progress](../in-progress/README.md).
- Update the audit only after a new verification run; do not mark work complete based on code presence or compilation alone.
- Keep sensitive data, credentials, and private environment details out of audit records.

- [2026-12-21-rights-holder-provenance-audit.md](2026-12-21-rights-holder-provenance-audit.md) — Proposed Licensor Adhitia Dwima, repository evidence, ownership gaps, third-party review, and license-activation gates.
- [2026-12-21-source-code-ownership-audit.md](2026-12-21-source-code-ownership-audit.md) — Git history, source-file scan, ownership gaps, and activation decision.
- [2026-12-21-rust-dependency-license-inventory.md](2026-12-21-rust-dependency-license-inventory.md) — Exact 82 third-party Cargo.lock crate versions and declared license metadata.
- [source-provenance-register.csv](source-provenance-register.csv) — File-level provenance register for all 77 Rust and C source files in the reviewed snapshot.
