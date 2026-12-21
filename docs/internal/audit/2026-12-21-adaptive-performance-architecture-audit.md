# Adaptive Performance Architecture Gap Audit

**Audit date:** 2026-12-21  
**Repository:** https://github.com/adhitiad/shakilla  
**Branch:** main  
**Review type:** architecture and task-scope review; no kernel/runtime implementation changed

## Objective

Translate the proposed goal—automatically improving multitasking, storage, graphics and parallel computation—into bounded engineering tasks with measurable acceptance criteria. The intended design is an Adaptive Performance Manager that selects validated subsystem policies from telemetry and hardware capability data.

## Baseline observations

- **CPU scheduling:** The public architecture documents cooperative and syscall-bound scheduling, not arbitrary user-mode timer preemption. The documented QEMU profile uses one virtual CPU. TASK-13 owns timer preemption, AP startup, per-CPU scheduling and CPU load balancing.
- **Memory:** Physical frame allocation and page tables exist, but the documented kernel heap is fixed-size, page faults are fatal and demand paging is absent. TASK-14 owns virtual-memory maturity, accounting, reclamation and TLB correctness.
- **Storage:** TASK-07 defines the VFS and persistent writable-storage foundation. Current documented paths include initramfs-backed reads and an in-memory writable filesystem; they do not establish a persistent, general block I/O stack. TASK-15 owns device drivers; TASK-18 owns block request queueing, caching and I/O policy above those drivers.
- **Graphics:** The documented baseline includes a bootloader framebuffer, VGA text output and a UVC preview rendered as a VGA text-mode mosaic. These are not a general compositor or hardware-accelerated graphics pipeline. TASK-15 owns low-level display/GPU device integration; TASK-19 owns software composition and graphics-pipeline behavior above the driver boundary.
- **CPU acceleration:** TASK-16 owns CPUID capability detection, safe FPU/SIMD state handling, cache-local optimization and CPU-side acceleration. SIMD is not GPU acceleration.
- **Parallel execution:** Multiple user threads and a basic scheduler path exist, but a bounded task-graph/worker runtime and verified multicore scaling are not documented. TASK-13 owns kernel scheduling; TASK-20 owns the higher-level CPU work runtime.
- **Measurement:** The documented PIT-backed performance counter has 10 ms granularity. A unified benchmark/telemetry contract and comparable subsystem measurements are not established. TASK-17 provides that evidence layer.
- **Automatic tuning:** No validated cross-subsystem policy controller is documented. TASK-21 must depend on the telemetry and bounded controls delivered by the preceding tasks.

## Architecture decision

Use a layered, deterministic controller:

1. Detect supported hardware capabilities and subsystem controls.
2. Collect bounded telemetry with documented units, time resolution and measurement overhead.
3. Classify observable workload/resource conditions; support unknown or ambiguous classifications.
4. Select one bounded policy change through subsystem-owned interfaces.
5. Evaluate the result against a comparable baseline, with fairness, correctness and resource safety as hard constraints.
6. Roll back to the last known safe policy when metrics regress, a subsystem faults or telemetry becomes unreliable.

The initial implementation must be rule-based. Machine-learning policy selection is not a prerequisite and must not execute in interrupt context or critical kernel paths. The controller must be disableable and retain a safe static fallback.

## Task allocation and ownership

- [TASK-13 — Preemptive Scheduler and SMP Foundation](../in-progress/TASK-13-preemptive-scheduler-and-smp-foundation.md): timer preemption, AP startup, per-CPU scheduling, affinity and kernel load balancing.
- [TASK-14 — Virtual Memory and Memory Manager Maturity](../in-progress/TASK-14-virtual-memory-and-memory-manager-maturity.md): VM regions, faults, allocator strategy, accounting, reclamation and TLB correctness.
- [TASK-15 — Driver Framework and Hardware Support Matrix](../in-progress/TASK-15-driver-framework-and-hardware-support-matrix.md): low-level device discovery, driver lifecycle, DMA, interrupts and named hardware targets.
- [TASK-16 — CPU Feature Detection, Cache Locality, SIMD and Multi-Core Acceleration](../in-progress/TASK-16-cpu-feature-cache-simd-multicore-acceleration.md): CPU feature safety, FPU/SIMD context and measured CPU kernels.
- [TASK-17 — Performance Telemetry and Benchmark Framework](../in-progress/TASK-17-performance-telemetry-and-benchmark-framework.md): common metrics, reproducible benchmark harness and regression evidence.
- [TASK-18 — Storage I/O Optimization](../in-progress/TASK-18-storage-io-optimization.md): block request lifecycle, bounded asynchronous queues, cache policy and storage benchmarks. TASK-07 retains VFS/filesystem semantics; TASK-15 retains controller drivers.
- [TASK-19 — Graphics Pipeline and GPU Acceleration](../in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md): software rendering/composition, presentation and graphics pipeline. TASK-15 retains low-level GPU/display drivers.
- [TASK-20 — Parallel Compute Runtime](../in-progress/TASK-20-parallel-compute-runtime.md): bounded CPU task runtime and task dependencies. TASK-13 retains kernel scheduling/load balancing; TASK-16 retains CPU feature dispatch.
- [TASK-21 — Adaptive Performance Manager](../in-progress/TASK-21-adaptive-performance-manager.md): telemetry-based deterministic policy orchestration, safety limits, hysteresis and rollback.

## Important constraints

- More CPU cores, I/O queues, cache or SIMD instructions do not automatically improve every workload. Contention, memory bandwidth, queue depth, synchronization and cache pollution can make performance worse.
- An operating system cannot safely split every arbitrary single-threaded program into parallel tasks. Parallel speedup requires independent work, explicit task boundaries or application/runtime cooperation.
- CPU SIMD and GPU acceleration are different hardware paths and must have separate drivers, tests and claims.
- Framebuffer output and software composition are not proof of GPU acceleration.
- A storage write acknowledged by software is not necessarily durable on media; flush/barrier behavior and reboot/failure tests are required.
- Adaptive policies must not bypass subsystem ownership, memory protection, interrupt safety, device validation or manual safety limits.
- Performance comparisons require the same hardware, workload, build and measurement method. QEMU results validate behavior and regression trends, not physical-hardware performance parity.

## Conclusion

TASK-17 through TASK-21 provide the missing measurement, storage, graphics, parallel-runtime and adaptive-policy work packages. They complement rather than replace TASK-13 through TASK-16 and TASK-07. All new tasks are planning documents with status **Not started**. No optimization, GPU capability, parallel speedup or automatic performance gain is claimed as implemented.
