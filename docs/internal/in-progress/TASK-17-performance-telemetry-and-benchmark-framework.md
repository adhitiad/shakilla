# TASK-17 — Performance Telemetry and Benchmark Framework

- Priority: P1
- Status: Not started
- Depends on: TASK-01, TASK-10
- Coordinates with: TASK-13, TASK-14, TASK-15, TASK-16 and later performance tasks

## Objective

Create a reproducible measurement foundation for kernel and OS performance. This task provides instrumentation, benchmark methodology, result formats and regression analysis; it does not optimize a subsystem or claim that Shakilla is faster than another operating system.

## Current baseline and gap

The documented timer currently exposes a PIT-backed counter with 10 ms resolution. Existing documentation does not establish a unified benchmark harness, stable latency distributions, per-CPU counters, block-I/O metrics or frame-time measurements. A single timing number or a QEMU boot pass is not adequate performance evidence.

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

- [ ] Document the metric schema, clock contract, units, counter semantics and known measurement limits.
- [ ] Add a low-overhead monotonic timing abstraction with an explicitly tested fallback.
- [ ] Add bounded tracing/counter collection and report dropped events.
- [ ] Add a benchmark runner with warm-up, repeated samples and machine-readable output.
- [ ] Add baseline tests for available scheduler, allocator and memory-copy paths.
- [ ] Define extension points for storage, graphics and parallel-runtime benchmarks without marking those metrics implemented.
- [ ] Add telemetry items: logical-core/thread count (from TASK-16), total RAM size and per-bank breakdown (from TASK-14), VRAM size per GPU (from TASK-19), storage device count and models (from TASK-15), selected boot device.
- [ ] Record environment/build metadata and exact commit SHA with every result.
- [ ] Validate that instrumentation can be disabled and quantify its overhead.
- [ ] Add CI correctness checks for benchmark schema and runner behavior; keep noisy performance thresholds advisory until stable baselines exist.
- [ ] Publish the first baseline report with explicit unsupported/unmeasured metrics.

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
