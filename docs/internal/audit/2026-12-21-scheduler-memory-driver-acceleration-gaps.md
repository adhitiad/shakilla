# Scheduler, Virtual Memory, Driver and CPU Acceleration Gap Audit

**Audit date:** 2026-12-21  
**Repository:** [adhitiad/shakilla](https://github.com/adhitiad/shakilla)  
**Branch reviewed:** `main`  
**Baseline:** public architecture and API documentation retrieved during this task update  
**Review type:** design-gap audit; no runtime implementation was changed

## Executive summary

The user's requested capability gaps are valid in substance, with an important correction: Shakilla already has baseline implementations of a scheduler, physical memory allocator/page tables, and several low-level drivers. The gap is maturity, scalability, coverage, and measured hardware acceleration—not total absence of those subsystems.

The current documented state should not be described as Windows-like or feature-complete. Windows is a comparison reference, not a realistic single acceptance criterion. Shakilla must define selected hardware targets and prove each capability through tests and benchmarks.

## Findings

### GAP-01 — Scheduler exists but lacks full timer preemption and SMP proof

**Evidence:** `docs/public/architecture-overview.md` says scheduling occurs cooperatively and at syscall boundaries, with the quantum checked at syscall boundaries; it says there is no timer-driven switch in arbitrary user code. The documented QEMU command uses `-smp 1`.

**Gap:** no verified multi-core AP bring-up, per-CPU scheduling, CPU affinity, run-queue balancing or multi-core stress results are documented.

**Action:** TASK-13 — Preemptive Scheduler and SMP Foundation. TASK-06 remains responsible for process/thread/handle lifecycle, not advanced scheduler optimization.

### GAP-02 — Memory management exists but virtual-memory maturity is limited

**Evidence:** architecture documentation describes a bitmap frame allocator for a configured 64 GiB range, a fixed 32 MiB kernel heap, 4-level page tables and basic address-space helpers. It also states that page faults are fatal and demand paging is absent. TASK-10 currently excludes demand paging, swap and huge pages.

**Gap:** no complete VMA/backing model, structured page-fault handling, demand-zero policy, mature accounting/reclamation, or verified SMP TLB shootdown contract is documented.

**Action:** TASK-14 — Virtual Memory and Memory Manager Maturity; TASK-10 remains the foundational invariant/stress-test task.

### GAP-03 — Driver support is not broad or complete

**Evidence:** source tree and architecture documentation show VGA text output, PS/2 input, PCI configuration access, UHCI/USB and HID-related code. API documentation lists GUI, networking, audio, drivers and power management as not implemented broadly. Source presence is not evidence of an operational physical driver.

**Gap:** no general driver lifecycle/resource/DMA model or complete support matrix is established. Modern controllers and device classes need separate targets and end-to-end tests.

**Action:** TASK-15 — Driver Framework and Hardware Support Matrix. TASK-09 continues validating the existing USB implementation.

### GAP-04 — CPU hardware acceleration is not yet established

**Evidence:** boot flow enables SSE/x87, but architecture documentation states FPU/SSE state is not saved/restored because the initial configuration was single-threaded. QEMU tests use one CPU. No measured CPUID dispatch or SIMD performance suite is documented.

**Gap:** no verified per-thread FPU/SIMD context handling, optional CPU feature dispatch, cache-locality benchmark suite, or multi-core scaling benchmark.

**Action:** TASK-16 — CPU Feature Detection, Cache Locality, SIMD and Multi-Core Acceleration. SMP scheduling and load balancing remain in TASK-13; GPU/display drivers remain in TASK-15.

### GAP-05 — Architecture documentation contains a scheduler/process contradiction

The architecture overview first describes multiple threads and a scheduler, but a later process-environment paragraph says there is exactly one process and one thread and no scheduler/context switching. That later statement is inconsistent with the scheduler and thread APIs described elsewhere.

**Action:** correct the stale paragraph as part of the documentation updates associated with TASK-13.

## Scope guardrails

- Do not describe the scheduler as absent; describe its current cooperative/syscall-bound behavior and missing timer preemption/SMP maturity.
- Do not describe memory management as absent; describe the baseline allocator/page tables and missing VM lifecycle/fault/reclamation features.
- Do not describe every driver as absent; distinguish existing code from tested device support.
- Do not conflate CPU SIMD/cache locality with GPU acceleration.
- Do not use “same as Windows” as a binary acceptance criterion. Use named capabilities, hardware/device matrices, automated tests and comparative performance evidence only where environments are comparable.

## Linked tasks

- [TASK-06 — Process, Thread and Handle Lifecycle](../in-progress/TASK-06-process-thread-and-handle-lifecycle.md)
- [TASK-09 — USB Driver Validation](../in-progress/TASK-09-usb-driver-validation.md)
- [TASK-10 — Memory-Management Invariants and Stress Tests](../in-progress/TASK-10-memory-management-invariants.md)
- [TASK-13 — Preemptive Scheduler and SMP Foundation](../in-progress/TASK-13-preemptive-scheduler-and-smp-foundation.md)
- [TASK-14 — Virtual Memory and Memory Manager Maturity](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md)
- [TASK-15 — Driver Framework and Hardware Support Matrix](../in-progress/TASK-15-driver-framework-and-hardware-support-matrix.md)
- [TASK-16 — CPU Feature Detection, Cache Locality, SIMD and Multi-Core Acceleration](../in-progress/TASK-16-cpu-feature-cache-simd-multicore-acceleration.md)

## Conclusion

The gap is confirmed at the level of documented architecture and missing validation evidence. The tasks define the engineering work and measurable acceptance criteria; they do not claim the capabilities are already implemented. No task is marked Done.
