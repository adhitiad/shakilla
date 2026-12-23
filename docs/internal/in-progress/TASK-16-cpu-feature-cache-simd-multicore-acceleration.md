# TASK-16 — CPU Feature Detection, Cache Locality, SIMD and Multi-Core Acceleration

- Priority: P2
- Status: Not started
- Evidence: `docs/public/architecture-overview.md` (Boot flow; Scheduler and threads; QEMU configuration)
- Depends on: TASK-10, TASK-13, TASK-14

## Objective

Introduce measured CPU-side acceleration and architecture-aware optimizations after memory and SMP foundations are safe. Optimize real kernel workloads rather than adding SIMD or cache code without demonstrated benefit.

## Important distinction

CPU caches are hardware-managed structures; an operating system does not “turn cache on” in the same way it enables a driver. The OS and kernel can improve locality, alignment, memory placement, per-CPU data access and cache-coherency behavior. SIMD is a CPU instruction capability that requires feature detection, safe enablement and correct architectural state management. Multi-core execution depends on TASK-13.

This task covers CPU-side optimization. GPU/display acceleration belongs to the graphics driver program in TASK-15 and is not implied by SIMD support.

## Current baseline and gap

The architecture documentation says SSE/x87 is enabled during boot, but FPU/SSE state is not currently saved/restored between threads. QEMU test runs are configured with one virtual CPU. No verified CPUID-based feature-dispatch framework or performance evidence for optimized SIMD kernel routines is documented.

## Scope

### CPU capability discovery
- Add CPUID-based feature and topology discovery with vendor, family/model, cache topology, core/thread counts and supported instruction sets.
- Check OS-managed state requirements before using XSAVE/AVX-family features; use XGETBV only when CPUID indicates OSXSAVE support.
- Define a per-CPU capability structure and safe fallback path for CPUs missing optional features.
- Do not assume AVX2, AVX-512 or identical capabilities across all CPUs.
- Expose each CPU's core count, thread count and per-core logical-processor IDs to the scheduler (TASK-13) and parallel compute runtime (TASK-20) so multi-thread workloads can be mapped one thread per logical core when desired.
- Require safe multi-thread context handling: no shared state corruption across threads on different CPUs, correct interrupts-on/off semantics per CPU, and explicit spinlock/memory-ordering rules for scheduler-shared structures.

### FPU/SIMD context correctness
- Define FPU/x87/SSE state initialization, ownership, save/restore and exception behavior across thread creation, context switch, migration and interrupt entry.
- Select eager or lazy state handling based on correctness and measured cost; avoid enabling lazy switching without handling ownership races.
- Add tests that verify independent floating-point/SIMD state across threads on one and multiple CPUs.

### Cache- and memory-aware optimization
- Measure and improve cache locality, data alignment, cache-line sharing, false sharing and hot/cold data layout.
- Consider per-CPU caches/pools for allocator hot paths only after TASK-14 provides allocator accounting and benchmarks.
- Implement scalar reference routines plus optional SIMD implementations for justified hot paths (for example memory zero/copy, checksum or image/pixel transforms if those workloads exist).
- Dispatch to the best supported routine at runtime or build time with a deterministic scalar fallback.
- Use prefetching, non-temporal stores or cache-specific tuning only when benchmarks show repeatable improvement on target hardware.

### Multi-core performance
- Benchmark contention, cache-line bouncing, per-CPU queues and memory bandwidth under TASK-13's SMP scheduler.
- Do not duplicate scheduler/load-balancing work owned by TASK-13.
- Measure single-core and multi-core scaling separately and identify bandwidth- or lock-bound workloads.

## Checklist

- [ ] Document CPUID feature and cache/topology discovery, including unavailable/virtualized feature behavior.
- [ ] Add safe feature checks and scalar fallback for all optional instruction paths.
- [ ] Expose per-CPU core/thread counts and logical-processor IDs to TASK-13 (scheduler) and TASK-20 (parallel runtime); verify mapping under QEMU -smp N.
- [ ] Implement safe multi-thread context handling: verify no state corruption across threads on different CPUs, correct interrupt semantics, and explicit spinlock/memory-ordering for scheduler-shared structures.
- [ ] Implement per-thread FPU/SSE context save/restore and verify thread isolation.
- [ ] Gate AVX/AVX2/AVX-512 code on both hardware features and required OS-managed state.
- [ ] Establish benchmark baselines for memory zero/copy, page allocation, context switching and selected real kernel workloads.
- [ ] Add scalar reference and optimized SIMD variants for measured hot paths only.
- [ ] Add differential tests over aligned, unaligned, zero-length, boundary and randomized inputs.
- [ ] Measure cache locality, false sharing, lock contention and memory-bandwidth effects.
- [ ] Test on QEMU CPU models with restricted features and on named physical CPUs where available.
- [ ] Record compiler flags, CPU model, microcode/virtualization state, frequency policy, sample count and variance.
- [ ] Require repeatable performance gains without correctness or worst-case latency regression.
- [ ] Document GPU acceleration separately under TASK-15; do not label CPU SIMD as GPU acceleration.

## Acceptance criteria

- No optional instruction executes unless both CPU capability and OS state prerequisites are verified.
- FPU/SIMD state remains isolated across thread switches, migration and multi-core execution.
- Each optimized routine has a scalar reference, differential correctness tests and feature-safe fallback.
- Benchmarks are reproducible and show a material improvement on at least one documented workload without regression outside the agreed tolerance.
- Cache and multi-core claims are backed by measurements, not merely by using aligned structures or enabling more QEMU CPUs.

## Out of scope

- Claiming performance parity with Windows, Linux or another commercial OS.
- GPU compute, DirectX/Vulkan compatibility or vendor-specific GPU acceleration; these require driver and graphics/compute API tasks under TASK-15.
- Automatic optimization for all processors, NUMA systems or heterogeneous CPU clusters.
- SIMD acceleration of code paths that are not measured as bottlenecks.
