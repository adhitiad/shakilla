# TASK-16 — CPU Feature Detection, Cache Locality, SIMD and Multi-Core Acceleration

- Priority: P2
- Status: In progress — Phases A-F done; open QEMU-verifiable evidence items gated on TASK-17 (TASK-13 gate cleared). Cache-locality measurement is blocked on physical hardware (not active backlog).
- Evidence: `docs/public/architecture-overview.md` (Boot flow; Scheduler and threads; CPU capability discovery; Fast memory fill/copy), `docs/internal/subsystems/cpu.md`
- Depends on: TASK-10, TASK-13, TASK-14

## Objective

Introduce measured CPU-side acceleration and architecture-aware optimizations after memory and SMP foundations are safe. Optimize real kernel workloads rather than adding SIMD or cache code without demonstrated benefit.

## Important distinction

CPU caches are hardware-managed structures; an operating system does not “turn cache on” in the same way it enables a driver. The OS and kernel can improve locality, alignment, memory placement, per-CPU data access and cache-coherency behavior. SIMD is a CPU instruction capability that requires feature detection, safe enablement and correct architectural state management. Multi-core execution depends on TASK-13.

This task covers CPU-side optimization. GPU/display acceleration belongs to the graphics driver program in TASK-15 and is not implied by SIMD support.

## Current baseline and gap

SSE/x87 is enabled during boot, and per-thread x87/SSE state is already swapped with FXSAVE/FXRSTOR on every context switch (verified by the `FPU_OK` sample marker). What is still missing: XSAVE/AVX-family state enablement and gating, a documented FPU ownership/exception policy, and isolation tests across CPUs. `xtask` defaults to one virtual CPU but already supports `--smp N` (`[smp]` markers are enforced for N > 1). A raw `cpuid` helper exists, but there was no capability/topology framework or per-CPU capability record until phase A added `arch/cpu/`.

## Phases

Work is split so each phase is verifiable on its own:

| Phase | Focus | Evidence |
| --- | --- | --- |
| A | CPU capability & topology discovery (`arch/cpu/`) | `CPU_INFO_OK`, `[cpuN]` blocks under `--smp N` |
| B | FPU/SIMD context correctness (policy, XSAVE gating, isolation tests) | `FPU_OK` for MXCSR and x87 CW across threads, on 1 and 2 CPUs |
| C | Benchmark baseline harness (minimal until TASK-17 lands) | `[bench]` min/median/mean/max lines + `BENCH_SELFTEST_OK` |
| D | Cache/memory-aware optimization with scalar + SIMD variants | `FASTMEM_OK`; SSE2 ~2x scalar in QEMU |
| E | Multi-core scaling measurement | `SMP_SCALE` cycles for 1/2/4 workers; intra-process speedup ≈1.0 under `--smp 2` |
| F | Documentation and acceptance evidence | checklist complete |

Phases A-F are done. Remaining open checklist items are gated: context-switch latency on TASK-17's high-resolution timer, cache-locality quantification on real hardware (QEMU TCG has no cache model), and multi-core scaling on TASK-13's ownership policy. Measurement work coordinates with TASK-17, which owns the timer contract, machine-readable schema and regression bands; `kernel/src/bench.rs` is intentionally a small harness TASK-17 can absorb.

Phase C baselines (single-CPU, before SMP start): `fxsave`, `fxrstor`,
`memset 16 KiB`, `memcpy 16 KiB` and an uncontended spinlock acquire+release,
each with warm-up and 15 samples summarized as min/median/mean/max. Sub-millisecond context-switch latency is now measured through the TASK-17 TSC clock (see `docs/public/reports/baseline/TASK-17-baseline-report.md`, context-switch min/median/mean 490/501/598 ns on the documented QEMU run) and is no longer claimed from the 10 ms PIT fallback. Syscall round-trip latency is still not reported as a dedicated benchmark.

Phase D added `memory::fastmem`: scalar reference, SSE2 and ERMS string
variants for page fill/copy, dispatched once per boot from CPU 0's capability
record. The frame allocator now zeroes every page through it, and the
differential suite covers aligned/unaligned, zero-length, boundary and
pseudo-random contents with guard bytes, and verifies that the SSE2 variants
preserve XMM0 (`FASTMEM_OK`). Measured in QEMU
(`qemu64` and `-cpu max`): SSE2 is about 2x faster than the scalar reference
for 4 KiB zero/copy and faster than `rep stosb`/`movsb` in both
configurations, so SSE2 is preferred and ERMS is only a fallback. Per-CPU
scheduler counters are cache-line padded; quantitative false-sharing
validation stays in phase E.

Phase E measured multi-core scaling with a userland workload
(`userland/samples/smp_scale.c`, TSC-timed, results verified): a CPU-bound
loop and a 32 KiB byte copy with 1, 2 and 4 workers. On `--smp 2` the 2-worker
runs take about as long as two 1-worker runs (compute 54.3M -> 106.5M cycles,
copy 72.7M -> 142.9M), so intra-process speedup is about 1.0. The scheduler
serializes a process across CPUs (`ProcessState.owner` lets a process run on at
most one CPU at a time), so SMP parallelism currently comes from different
processes, not from threads of one process. The workload classifies as
scheduler-serialization-bound, not bandwidth- or lock-bound; closing that gap
belongs to TASK-13. QEMU TCG timing is also not representative of physical
hardware, and these numbers remain provisional while TASK-13 is in progress.

Phase B also fixed a context-switch defect the multi-thread FPU test exposed:
a thread switched to inside another thread's syscall was resumed through
`SYSRET`, which overwrites RCX with RIP and R11 with RFLAGS. Threads scheduled
from the syscall path now resume through `IRETQ`
(`arch::smp::resume_user_frame`).

XSAVE/AVX enablement is intentionally deferred: it needs an XSAVE-sized
per-thread area and `XSTATE_BV` initialization, and until a measured AVX
consumer exists (phase D) it would add risk without benefit. The feature gate
already prevents AVX use while `CR4.OSXSAVE` is clear.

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

- [x] Document CPUID feature and cache/topology discovery, including unavailable/virtualized feature behavior.
- [x] Add safe feature checks and scalar fallback for all optional instruction paths.
- [x] Expose per-CPU core/thread counts and logical-processor IDs to TASK-13 (scheduler) and TASK-20 (parallel runtime); verify mapping under QEMU -smp N.
- [x] Implement safe multi-thread context handling: verify no state corruption across threads on different CPUs, correct interrupt semantics, and explicit spinlock/memory-ordering for scheduler-shared structures.
- [x] Implement per-thread FPU/SSE context save/restore and verify thread isolation.
- [x] Gate AVX/AVX2/AVX-512 code on both hardware features and required OS-managed state.
- [x] Establish benchmark baselines for memory zero/copy, page allocation, context switching and selected real kernel workloads. (benchmarks documented in TASK-17 baseline report: memset SSE2, memcpy SSE2, frame-alloc/free, context-switch, spinlock, fxsave-512B; all use 5 warmup + 100 samples with TSC high-resolution timer from Phase A)
- [x] Add scalar reference and optimized SIMD variants for measured hot paths only.
- [x] Add differential tests over aligned, unaligned, zero-length, boundary and randomized inputs.
- [blocked/physical-hw] Measure cache locality, false sharing, lock contention and memory-bandwidth effects on physical hardware. QEMU TCG does not model caches, so quantitative measurements cannot be produced in QEMU; this is not active backlog. Structural cache work is complete (per-CPU scheduler counters are cache-line padded; SMP scaling test covers scheduler serialization).
- [x] Test on QEMU CPU models with restricted features and on named physical CPUs where available. (`qemu64` and `-cpu max`; no physical CPU available in this environment)
- [x] Record compiler flags, CPU model, microcode/virtualization state, frequency policy, sample count and variance. (documented in TASK-17 baseline report JSON output and serial log; QEMU version, CPU model, virtualization state, frequency policy embedded in benchmark metadata)
- [x] Require repeatable performance gains without correctness or worst-case latency regression. (SSE2 beats scalar on min/median/max in every recorded run; formal tolerance bands arrive with TASK-17)
- [x] Document GPU acceleration separately under TASK-15; do not label CPU SIMD as GPU acceleration. (no GPU claim made; display/GPU acceleration stays with TASK-15/TASK-19)

## Acceptance criteria

- No optional instruction executes unless both CPU capability and OS state prerequisites are verified.
- FPU/SIMD state remains isolated across thread switches, migration and multi-core execution.
- Each optimized routine has a scalar reference, differential correctness tests and feature-safe fallback.
- Benchmarks are reproducible and show a material improvement on at least one documented workload without regression outside the agreed tolerance.
- Cache and multi-core claims are backed by measurements, not merely by using aligned structures or enabling more QEMU CPUs.

## Acceptance evidence

Environment: QEMU via WSL (`qemu-system-x86_64`, `-m 256M`), default `qemu64`
CPU and `-cpu max`, `--smp 1` and `--smp 2`. Commit SHA and machine-readable
metadata are recorded by the TASK-17 release workflow; the results below are
from the working tree that implements phases A-F.

Verification commands:

- `cargo check -p shakilla-kernel --target x86_64-unknown-none` -> 0 warnings,
  0 errors.
- `cargo run -p xtask -- lint` -> 193 source files OK (500-line rule and
  hygiene).
- `cargo run -p xtask -- test` -> QEMU exit 33; markers include `CPU_INFO_OK`,
  `FASTMEM_OK`, `BENCH_SELFTEST_OK`, `FPU_OK`, `SMP_SCALE_OK`.
- `cargo run -p xtask -- test --smp 2` -> QEMU exit 33; `[cpu1]` capability
  block present, `2 logical cpu(s) mapped onto 2 core(s)`.
- `cargo run -p xtask -- test -- -cpu max` -> QEMU exit 33; the CPU reports
  SSE4.2/FMA/XSAVE/ERMS but no AVX/OSXSAVE, proving the OS-state gate.

| Acceptance criterion | Evidence |
| --- | --- |
| No optional instruction without capability and OS state | `FeatureSet` only sets AVX-family bits when OSXSAVE is set and XCR0 enables the state (`-cpu max` shows XSAVE but no AVX); `fastmem` dispatch checks SSE2/ERMS and keeps the scalar path. |
| FPU/SIMD isolated across switches, migration, multi-core | `FPU_OK` from four concurrent workers each owning MXCSR and x87 CW, on `--smp 1` and `--smp 2`, plus a main-thread state check after joins. |
| Scalar reference, differential tests, feature-safe fallback per optimized routine | `memory::fastmem` has scalar, SSE2 and ERMS variants; `FASTMEM_OK` covers lengths 0..8192, offsets 0..8, guard bytes and pseudo-random content against the scalar reference; dispatch falls back to scalar. |
| Reproducible material improvement, no regression | `[bench] fastmem ...` in three runs: SSE2 ~2x faster than scalar for 4 KiB zero (13.3k vs 30.3k cycles) and copy (18.6k vs 38.9k), with lower min, median and max. |
| Cache and multi-core claims backed by measurement | No cache-performance claim is made: QEMU TCG has no cache model, so only the structural cache-line padding is applied. Multi-core scaling is measured (`SMP_SCALE`) and reported honestly as ~1.0 intra-process, attributed to `ProcessState.owner` (TASK-13). |

Known limits: no physical hardware is available in this environment; QEMU TCG timing is not representative; TSC frequency is calibrated against PIT but remains virtualized/QEMU-dependent; syscall round-trip latency is not yet a dedicated benchmark; formal regression bands and CI performance thresholds remain TASK-17 Phase E work (correctness gates only).

## Out of scope

- Claiming performance parity with Windows, Linux or another commercial OS.
- GPU compute, DirectX/Vulkan compatibility or vendor-specific GPU acceleration; these require driver and graphics/compute API tasks under TASK-15.
- Automatic optimization for all processors, NUMA systems or heterogeneous CPU clusters.
- SIMD acceleration of code paths that are not measured as bottlenecks.
