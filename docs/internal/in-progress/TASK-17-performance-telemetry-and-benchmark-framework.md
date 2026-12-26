# TASK-17 — Performance Telemetry and Benchmark Framework

- Priority: P1
- Status: In progress — Phases A-D done and verified; Phase E/F partially closed (CI `verify-bench` correctness gate wired, baseline report present with unsupported=unavailable + overhead note). Fresh commit-linked BIOS/UEFI evidence refresh still required for final closure.
- Depends on: TASK-01, TASK-10
- Coordinates with: TASK-13, TASK-14, TASK-15, TASK-16 and later performance tasks

## Objective

Create a reproducible measurement foundation for kernel and OS performance. This task provides instrumentation, benchmark methodology, result formats and regression analysis; it does not optimize a subsystem or claim that Shakilla is faster than another operating system.

## Current baseline and gap

The documented timer currently exposes a PIT-backed counter with 10 ms resolution. Existing documentation does not establish a unified benchmark harness, stable latency distributions, per-CPU counters, block-I/O metrics or frame-time measurements. A single timing number or a QEMU boot pass is not adequate performance evidence.

Starting points already in the tree:

- `kernel/src/arch/interrupts.rs` exposes the 100 Hz PIT tick counter; `NtQueryPerformanceCounter` derives a 10 MHz virtual value from it. `arch::rdtsc_ordered()` exists but is uncalibrated against wall time.
- TASK-16 added `arch/cpu/` (model, features, topology per logical CPU) and `kernel/src/bench.rs` (15-sample warm-up microbenchmark harness using raw TSC cycles).
- TASK-14 added frame/heap/VM accounting snapshots and logs usable RAM banks at boot, but only the bank count is queryable.
- TASK-15 added the device registry and virtio-blk/AHCI/NVMe storage drivers. There is no generic block request API, GPU/VRAM driver, or boot-device selection yet.
- There is no kernel tracing ring, per-CPU telemetry registry, benchmark result schema, or host-side result envelope.

## Phases

Work is split so each phase has its own verifiable evidence. Marker names below are proposed until implemented.

| Phase | Focus | Exit evidence |
| --- | --- | --- |
| A | Measurement contract and monotonic clock | `CLOCK_OK`/`CLOCK_FALLBACK_OK`; schema/clock doc |
| B | Bounded telemetry counters and trace ring | `TELEMETRY_OK`/`TRACE_OK`; drop counts, off/on overhead |
| C | Benchmark framework and baseline benchmarks | `BENCH_FRAMEWORK_OK`; validated schema output and baseline values |
| D | Environment metadata and comparability | `META_OK`; canonical JSON result with explicit unavailable entries |
| E | Regression policy, CI checks and first baseline report | CI correctness gate green; published baseline report |
| F | Documentation and final acceptance evidence | checklist complete with commands, logs and commit evidence |

### Phase A — Measurement contract and monotonic clock

- Write the performance subsystem document (proposed `docs/internal/subsystems/performance.md`) covering the metric schema version 1, units, optional/unavailable representation, counter ownership, reset/read semantics, overflow behavior, sampling overhead, clock sources, resolution/accuracy metadata and privilege boundaries.
- Add the kernel monotonic timing abstraction: ordered TSC with frequency calibrated against the PIT during boot, with invariant/nonstop-TSC checks where CPUID reports them; keep the 100 Hz PIT tick as an explicitly tested low-resolution fallback. Report `source`, resolution, accuracy and whether the source is fallback.
- Selftests: monotonicity over repeated reads, calibrated frequency coherence against PIT, and a forced-fallback run that reports degraded resolution. Document which sub-tick measurements are unavailable on fallback.
- No external dependency. Do not claim sub-millisecond measurements from the PIT fallback.

Phase A is implemented (`kernel/src/perf/clock/`) and documented in
[`docs/internal/subsystems/performance.md`](../subsystems/performance.md):

- `perf::clock::init` runs on the BSP after IDT/PIC/PIT setup and before heap
  and SMP bring-up. It probes `CPUID.1:EDX[4]` and records
  `CPUID.80000007H:EDX[8]` when the extended leaf exists, calibrates the
  ordered TSC over 64 PIT ticks using the exact `1_193_182 / 11_931` divisor
  ratio, then validates 64 monotonic reads and an 8-tick PIT coherence window
  (5% tolerance). Any failure selects the PIT fallback with a logged reason.
- Every boot also runs a forced PIT-fallback candidate self-test (10 ms
  resolution, unavailable metadata, exact tick coherence). The 100 Hz PIT
  tick is still the IRQ timebase; `NtQueryPerformanceCounter` is unchanged.
- `docs/internal/subsystems/performance.md` defines metric schema v1, units,
  explicit unavailable envelopes, counter ownership, read/reset semantics,
  overflow, sampling-overhead obligations and the privilege boundary.
- `xtask test` requires `CLOCK_OK` and `CLOCK_FALLBACK_OK`; `CLOCK_FAIL`
  rejects a run. QEMU's default CPU reports `invariant_tsc=false`, so that
  flag is recorded as metadata and the boot selftests gate TSC selection.

### Phase B — Bounded telemetry counters and trace ring

- Add per-CPU and global counter collection with documented ownership, snapshot/reset semantics, overflow saturation/wrap and explicit unavailable values. Per-CPU blocks stay cache-line separated; collection must work on one CPU and be verified under `--smp 2` without assuming parallel scaling works.
- Add a bounded trace event ring that is disableable at runtime (disabled by default, invasive events off) and reports dropped events/loss indicators. Snapshot/dump goes to the kernel serial log; there is no untrusted user-mode read path.
- Instrument only selected existing points (boot milestones, scheduler dispatch/preempt/context switch, page faults, frame/heap alloc/free), reusing existing TASK-13/TASK-14 counters instead of duplicating them.
- Selftests for ring wrap and drop accounting; measure enabled-versus-disabled overhead with the Phase A clock so instrumentation overhead is quantified.

### Phase C — Benchmark framework and baseline suites

- Absorb `kernel/src/bench.rs` into the TASK-17 benchmark module: warm-up, repeated samples, iteration/sample counts, min/median/mean, p95/p99 only when sample count makes them meaningful, variance, throughput and error rate. Failures, timeouts and partial samples must stay visible.
- Keep microbenchmarks separate from workload tests. Implement the versioned machine-readable result output and a human-readable summary from the same result record.
- Define extension points for storage, graphics and parallel-runtime benchmarks that report them as unavailable until those subsystems expose testable interfaces; do not reserve or print fake values.
- Baseline suites for the paths available now: memory copy/zero (scalar/SSE2/ERMS), frame and heap allocation, demand-zero page faults, FPU save/restore, spinlock, context-switch/scheduling latency and fairness using the Phase A clock and Phase B trace hooks, boot milestones, and multi-process scaling with the TASK-13 scheduler. Keep the documented `ProcessState.owner` single-CPU-per-process limitation explicit.
- Runner selftests cover schema serialization, failure/timeout/partial-sample reporting and statistics with small deterministic inputs.

### Phase D — Environment metadata and comparability

- Collect guest metadata: exact commit SHA, build profile, compiler/toolchain/target from the build, CPU model/features and logical-core/thread counts from TASK-16, total RAM plus per-bank list from TASK-14 (expose queryable bank capacity/ranges because only the count is currently queryable), and storage device count/identity/capacity from TASK-15's device registry. A human-readable drive model is reported only when the driver exposes it; otherwise report the model as unavailable with a reason instead of guessing.
- Report VRAM per GPU (TASK-19, not started) and the selected boot device (blocked on TASK-15's bootloader/boot-device selection) as unavailable with an explicit reason. Never report missing metrics as zero.
- Add the host-side measurement envelope in `xtask`: record current date/time (ISO-8601), configured time zone offset/name, exact git commit and dirty state, build profile/toolchain, QEMU version/machine/firmware/CPU/RAM/storage arguments, timer source and workload parameters, merged with the guest result. Wall clock and time zone come from the host because the kernel has no RTC/time-zone service.
- Add a comparability fingerprint over hardware, configuration and workload fields. Comparing non-equivalent results marks them non-comparable with the differing fields listed; it never normalizes the differences away.

### Phase E — Regression policy, CI checks and first baseline report

- Store the first baselines with their full environment metadata and comparison rules. Establish baselines before choosing thresholds; keep performance trend thresholds advisory and tolerant of noisy virtualized QEMU timing.
- Separate correctness gates (schema validation, runner/selftest behavior, required markers) from performance trend alerts. Benchmark failures, timeouts and partial samples must remain visible in the result and CI output.
- Add CI correctness checks for the benchmark schema and runner behavior without failing builds on microsecond-scale timing noise.
- Publish the first baseline report with explicit unsupported/unmeasured metrics and known noise sources. Expected explicit gaps: GPU frame time and VRAM (TASK-19), generic block-I/O benchmarks until a stable request interface exists (TASK-18/TASK-15), thread-parallel scaling beyond the current TASK-13 ownership limit, and physical-hardware cache/memory measurements.

### Phase F — Documentation and final acceptance evidence

- Update the performance subsystem doc, `docs/public/architecture-overview.md`, the task checklist/acceptance table and backlog status with real commands, markers, BIOS/UEFI and `--smp 2` QEMU results, logs and commit links.
- Confirm every checklist item is either backed by evidence or explicitly marked unavailable with its gate. Do not claim speedups or cross-OS parity without a comparable baseline.
- Record handoff notes for TASK-13 (scheduling latency), TASK-18/TASK-15 (block I/O), TASK-19 (frame time/VRAM), TASK-20 (parallel runtime) and TASK-21 (telemetry consumer).

### Phase gates and dependencies

- Phase A/B have no external blocker.
- Phase C can measure the current scheduler/process scaling now; full thread-parallel scaling remains gated on TASK-13's ownership/scheduler work, and results must state that limit.
- Phase D's VRAM and boot-device fields stay explicit unavailable entries until TASK-19 and the TASK-15 bootloader work exist; RAM bank detail needs a small TASK-14 query extension.
- Storage, graphics and parallel-runtime suites remain extension points until their owning tasks expose testable interfaces.

## Scope

### Measurement contract
- Define monotonic time-source interfaces and resolution/accuracy metadata. Keep a low-resolution fallback and document which measurements cannot be made until a higher-resolution timer is available.
- Define metric units, sampling overhead, counter ownership, reset/read semantics, overflow behavior and privilege boundaries.
- Add counters only where their source is implemented and validated; report unavailable values explicitly rather than synthesizing them.
- Provide kernel tracing/ring-buffer or bounded event capture with loss/overflow indicators; tracing must be disableable and its overhead measurable.
- Define per-CPU and global counters without assuming SMP is already operational.

### Benchmark harness
- Establish reproducible kernel and workload benchmarks for boot milestones, context switches, scheduling latency/fairness, allocations/page faults, memory copy/zero, block I/O, graphics frame time and parallel scaling as the corresponding subsystems become testable.
- Keep microbenchmarks separate from end-to-end workload tests.
- Record warm-up, iteration count, sample count, median, p95/p99 where statistically meaningful, variance, throughput and error rate.
- Record exact commit, build profile, compiler/toolchain, CPU model/features, logical-core/thread count, total RAM, detected VRAM banks and sizes, storage device count and models (NVMe/SATA/virtio-blk with selected boot device), virtualization/QEMU configuration, timer source and workload parameters.
- Detect and report multiple memory banks (RAM) and multiple VRAM banks/GPUs if present; report each separately rather than aggregating into a single capacity number.
- Record current date/time and configured time zone with every benchmark/telemetry result so results are aligned to the current wall-clock time and reproducible across time zones.
- Provide machine-readable output (versioned JSON or another documented stable schema) and a human-readable summary.
- Compare results only when hardware, configuration and workload are sufficiently equivalent. Mark non-comparable results rather than normalizing away material differences.

### Regression handling
- Establish baselines before setting hard regression thresholds.
- Use tolerance bands that account for noisy virtualized CI; do not fail CI on unstable microsecond-scale timing.
- Separate correctness gates from performance trend alerts.
- Ensure benchmark failure, timeout and partial samples are visible in results.

## Checklist

- [x] Document the metric schema, clock contract, units, counter semantics and known measurement limits.
- [x] Add a low-overhead monotonic timing abstraction with an explicitly tested fallback.
- [x] Add bounded tracing/counter collection and report dropped events.
- [x] Add a benchmark runner with warm-up, repeated samples and machine-readable output.
- [x] Add baseline tests for available scheduler, allocator and memory-copy paths.
- [x] Define extension points for storage, graphics and parallel-runtime benchmarks without marking those metrics implemented.
- [x] Add telemetry items: logical-core/thread count (from TASK-16), total RAM size and per-bank breakdown (from TASK-14) - VRAM, storage, boot device reported as unavailable (gated on TASK-15/TASK-19).
- [x] Record environment/build metadata and exact commit SHA with every result (via `META_OK` marker and JSON metadata envelope).
- [x] Validate that instrumentation can be disabled and quantify its overhead.
- [x] Add CI correctness checks for benchmark schema and runner behavior (`xtask verify-bench`); keep noisy performance thresholds advisory until stable baselines exist.
- [x] Publish the first baseline report with explicit unsupported/unmeasured metrics (see `docs/public/reports/baseline/TASK-17-baseline-report.md`).

## Acceptance criteria

- Benchmark results are reproducible enough to compare repeated runs on a documented environment.
- Every result includes the commit and environment metadata required to interpret it.
- Missing metrics are reported as unavailable, not zero or inferred values.
- Timing resolution, measurement overhead, sample distribution and known sources of noise are documented.
- Correctness tests remain independent from performance thresholds, and no performance improvement is claimed without a comparable baseline.

## Out of scope

- Implementing scheduler, VM, storage, graphics or compute optimizations owned by other tasks.
- Claiming cross-OS superiority from dissimilar hardware or workloads.
- Enabling invasive tracing by default or allowing untrusted user processes to read privileged kernel telemetry.
- Predictive or machine-learning-based tuning; adaptive policy belongs to TASK-21 and must initially use deterministic rules.
