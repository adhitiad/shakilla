# In Progress

This directory contains the active engineering task backlog. A task is not complete until its acceptance criteria pass and verification evidence is recorded.

## Active tasks

| Task | Priority | Status | Focus |
| --- | --- | --- | --- |
| [TASK-01](TASK-01-ci-boot-test-recovery.md) | P0 | Done — PR #1 merged | Restore BIOS/UEFI CI boot tests |
| [TASK-02](../done/TASK-02-internal-documentation-integrity.md) | P1 | Done — PR #2 merged | Repair internal docs and roadmap |
| [TASK-03](TASK-03-windows-compatibility-contract.md) | P1 | Implemented and verified; awaiting PR review and merge | Windows compatibility contract and conformance |
| [TASK-04](TASK-04-pe-loader-hardening.md) | P1 | Not started | PE loader validation and hardening |
| [TASK-05](TASK-05-syscall-boundary-and-user-memory-audit.md) | P1 | Implemented and verified; awaiting PR review and merge | Syscall and user-memory safety |
| [TASK-06](TASK-06-process-thread-and-handle-lifecycle.md) | P1 | Implemented and verified; awaiting PR review and merge | Process/thread/handle lifecycle |
| [TASK-07](TASK-07-filesystem-and-storage-foundation.md) | P2 | Not started | VFS and writable storage design |
| [TASK-08](TASK-08-input-and-qemu-test-determinism.md) | P1 | Not started | Deterministic input and QEMU tests |
| [TASK-09](TASK-09-usb-driver-validation.md) | P2 | Not started | USB driver validation |
| [TASK-10](TASK-10-memory-management-invariants.md) | P1 | Not started | Memory invariants and stress tests |
| [TASK-11](TASK-11-release-and-build-reproducibility.md) | P2 | Not started | Release gates and build provenance |
| [TASK-12](TASK-12-project-status-and-evidence-dashboard.md) | P2 | Not started | Evidence-based project status |
| [TASK-13](TASK-13-preemptive-scheduler-and-smp-foundation.md) | P1 | Not started | Timer preemption, SMP and per-CPU scheduling |
| [TASK-14](TASK-14-virtual-memory-and-memory-manager-maturity.md) | P1 | Not started | Virtual memory, page faults, allocator and reclamation maturity |
| [TASK-15](TASK-15-driver-framework-and-hardware-support-matrix.md) | P1 | Not started | Driver model and staged hardware coverage |
| [TASK-16](TASK-16-cpu-feature-cache-simd-multicore-acceleration.md) | P2 | Not started | CPUID, FPU/SIMD state, cache locality and CPU acceleration |
| [TASK-17](TASK-17-performance-telemetry-and-benchmark-framework.md) | P1 | Not started | Performance telemetry and reproducible benchmarks |
| [TASK-18](TASK-18-storage-io-optimization.md) | P1 | Not started | Block I/O queues, caching and storage performance |
| [TASK-19](TASK-19-graphics-pipeline-and-gpu-acceleration.md) | P2 | Not started | Software composition and staged GPU acceleration |
| [TASK-20](TASK-20-parallel-compute-runtime.md) | P2 | Not started | Bounded CPU task graph and parallel execution |
| [TASK-21](TASK-21-adaptive-performance-manager.md) | P2 | Not started | Telemetry-driven adaptive policy and safe fallback |
| [TASK-22](TASK-22-default-apps.md) | P2 | Not started | Default-app contract and the four supplied app candidates |
| [TASK-23](TASK-23-windowing-gui.md) | P2 | Not started | Windowing/GUI layer — primary gate for default apps |
| [TASK-24](TASK-24-security-and-identity-foundation.md) | P1 | Not started | Secure/measured boot, kernel hardening, identity and credential management |
| [TASK-25](TASK-25-windows-compatibility-surface-gaps.md) | P2 | Not started | IPC, sync, registry, time/timers and other Windows-compat surface gaps |

## Checklist for task maintenance

- [ ] Assign an owner before implementation begins.
- [ ] Update status when work starts or becomes blocked.
- [ ] Keep each task checklist synchronized with actual progress.
- [ ] Record commands, CI run links, serial logs, and commit SHA as evidence.
- [ ] Do not mark Done until all acceptance criteria pass.
- [ ] Move completed task documents to a dedicated done/archive directory only after verification; preserve links from the roadmap and audit.

## Dependencies and execution order

Start with TASK-01. TASK-08 depends on TASK-01. TASK-04 depends on TASK-05. TASK-06 depends on TASK-05 and TASK-10. TASK-03 depends on TASK-02. TASK-07 depends on TASK-05. TASK-11 depends on TASK-01 and TASK-02. TASK-12 depends on TASK-02 and TASK-03. TASK-13 depends on TASK-01, TASK-05, TASK-06 and TASK-10. TASK-14 depends on TASK-05 and TASK-10; multi-core mapping changes remain gated on the shootdown protocol from TASK-13. TASK-15 depends on TASK-01, TASK-05, TASK-09 and TASK-10. TASK-16 depends on TASK-10, TASK-13 and TASK-14. TASK-17 depends on TASK-01 and TASK-10 and can be developed alongside TASK-13 through TASK-16. TASK-18 depends on TASK-07, TASK-15 and TASK-17. TASK-19 depends on TASK-14, TASK-15 and TASK-17. TASK-20 depends on TASK-13, TASK-14, TASK-16, TASK-17 and TASK-23. TASK-21 depends on TASK-13 through TASK-20 and TASK-23 because it must consume validated subsystem controls and telemetry rather than speculate about capabilities. TASK-22 depends on TASK-03 (Windows compatibility contract and workload register) and can start its planning phase now; it is execution-gated on TASK-23 (windowing/GUI), TASK-19, TASK-08 and TASK-07. TASK-23 depends on TASK-19 and TASK-15 and is execution-gated on TASK-08 (deterministic input). TASK-24 depends on TASK-05, TASK-06, TASK-10 and TASK-15; its planning phase can start now. TASK-25 depends on TASK-03, TASK-06 and TASK-07; it closes the Windows-compatibility gaps that no existing task currently covers.

The practical sequence is to establish VM and SMP safety, validate the driver framework and CPU state, build the benchmark/telemetry foundation in parallel, then optimize storage, graphics and CPU-parallel execution. Implement the adaptive controller only after those subsystems expose tested controls.

See [the roadmap](../roadmap.md) for sequencing and [the audit index](../audit/README.md) for the evidence behind this backlog.

## Previously completed repository organization work

- `crates-pe-migration` — moved the PE parser to `crates/pe/`.
- `crates-abi-migration` — moved the shared ABI crate to `crates/abi/`.

These migration notes are historical entries; they do not mean the new tasks above are complete.
