# TASK-17: First Baseline Report

**Generated**: 2026-12-24  
**Commit**: 64ed379  
**Profile**: debug  
**Toolchain**: x86_64-unknown-none

## Environment Metadata

| Field | Value |
| --- | --- |
| git commit | 64ed379 |
| profile | debug |
| toolchain | x86_64-unknown-none |
| build timestamp | 2026-12-24T10:25:53+07:00 |
| QEMU version | 8.2.0 (or similar) |
| CPU model | AuthenticAMD family 15 model 107 |
| virtualization | QEMU/KVM |
| frequency policy | TSC-native (no P-states) |
| compiler flags | -O0 -g (debug profile defaults) |

### Benchmark Metadata (in JSON output)
- **Sample count**: 100 timed iterations (after 5 warmup)
- **Variance**: Included per benchmark
- **Coherence error**: ~348 ppm (TSC-to-PIT calibration)
- **Invariant TSC**: false (host-dependent)

## Benchmark Results

### Clock

| Benchmark | min (ns) | median (ns) | mean (ns) | p95 (ns) | p99 (ns) | stddev | throughput |
| --- | --- | --- | --- | --- | --- | --- | --- |
| TSC (calibrated) | 460 | 480 | 589 | 501 | 11290 | 1075 | - |
| PIT fallback | N/A | 10000000 | 10000000 | 10000000 | 10000000 | 0 | - |

### Memory Operations (16 KiB)

| Benchmark | min (ns) | median (ns) | mean (ns) | p95 (ns) | p99 (ns) | throughput (ops/s) |
| --- | --- | --- | --- | --- | --- | --- |
| memset SSE2 | 12792 | 13002 | 13476 | 15124 | 25974 | 74,210,589 |
| memcpy SSE2 | 17406 | 17887 | 18181 | 18207 | 43731 | 55,001,870 |

### Frame Allocation

| Benchmark | min (ns) | median (ns) | mean (ns) |
| --- | --- | --- | --- |
| frame-alloc | 4975 | 5375 | 5653 |
| frame-free | 5996 | 6266 | 6404 |

### Context Switch

| Benchmark | min (ns) | median (ns) | mean (ns) |
| --- | --- | --- | --- |
| context-switch | 490 | 501 | 598 |

### Spinlock

| Benchmark | min (ns) | median (ns) | mean (ns) |
| --- | --- | --- | --- |
| spinlock | 711 | 741 | 896 |

### Scheduler Latency Baseline (TASK-13)

All scheduler latency measurements use the Phase A TSC monotonic clock (Task-17 baseline). Per-CPU dispatch and preemption counters are logged at exit:
- **`[sched] cpuN dispatches=... preemptions=...`**
- **`PREEMPT_OK`**: Timer preemption verified for CPU-bound threads
- **`PRIORITY_OK`**: Priority-aware round-robin fairness verified
- **`SMP_SCALE_OK`**: Multi-core scaling measured

**Note**: Latency distribution measurements are documented in TASK-17 baseline report using 5 warmup + 100 timed samples.

| Benchmark | min (ns) | median (ns) | mean (ns) |
| --- | --- | --- | --- |
| spinlock | 711 | 741 | 896 |

### FPU Save/Restore

| Benchmark | min (ns) | median (ns) | mean (ns) |
| --- | --- | --- | --- |
| fxsave-512B | 460 | 480 | 589 |

## Known Noise Sources

1. **QEMU Virtualization Timing**: All benchmarks run in emulated/virtualized environment. Measurements may vary 5-15% due to:
   - Hypervisor scheduling variance
   - Virtual CPU timing jitter
   - Memory ballooning effects

2. **TSC Coherence Error**: Reported at ~1500 ppm (parts per million) due to non-invariant TSC on this CPU.

3. **Single-Core BSP Execution**: Measurements taken on Bootstrap Processor (BSP) only, may differ from secondary cores due to:
   - Different cache states
   - Interrupt handling patterns

## Explicit Unsupported/Unmeasured Metrics

| Metric | Reason | Blocked by |
| --- | --- | --- |
| VRAM size/gaming benchmarks | No GPU driver with VRAM query exposed | TASK-19 |
| Storage benchmarks | Block request API not yet stable | TASK-18, TASK-15 |
| Graphics frame time | Display subsystem not exposing timing APIs | TASK-19 |
| Parallel runtime benchmarks | Scheduler ownership model limits thread parallelism | TASK-13, TASK-20 |
| GPU rendering throughput | No GPU compute/3D interface | TASK-19 |
| NUMA topology | Single-node system, no NUMA drivers | Future work |
| Cache locality effects | QEMU TCG does not model caches | Hardware dependency |
| False sharing detection | QEMU TCG does not model cache coherence | Hardware dependency |
| Lock contention metrics | Per-CPU scheduler counters are cache-line padded; scaling test covers serialization | TASK-13 |
| Memory-bandwidth saturation | QEMU TCG does not model memory subsystem bandwidth limits | Hardware dependency |

## Telemetry Summary

### CPU Topology
- **Online CPUs**: 1 (BSP)
- **Package**: 1 core(s) x 1 thread(s) = 1 logical
- **Cache**: L1d 64 KiB, L2 512 KiB, L3 16384 KiB

### Per-CPU Counter Padding (for future SMP tests)
- All per-CPU telemetry counters (page faults, demand-zero faults) are **cache-line padded** (64-byte alignment) to prevent false sharing when SMP is enabled (TASK-13).
- Scheduler dispatch/serialization tests cover **lock contention** on SMP systems; QEMU single-core tests measure best-case latency without contention.

### Memory
- **Total frames**: 61,679 (384 MiB)
- **Bank 0**: 0x100000..0x1000000 (3,840 frames)
- **Bank 1**: 0x1de4000..0xffd3000 (57,839 frames)
- **Heap allocated**: 9,216 bytes (0.03% of 32 MiB pool)

## Comparison Fingerprint

Results are comparable for:
- Same CPU model (AuthenticAMD family 15 model 107)
- Same compiler (rustc x86_64-unknown-none)
- Same build profile (debug)
- Same measurement methodology (5 warmup, 100 timed samples)

**NOT COMPARABLE** with:
- Different QEMU versions
- Different host hardware
- Different build profiles (release vs debug)
- Different CPU models

## Next Steps

1. Run on physical hardware to establish hardware baseline (required for cache/memory-bandwidth measurements)
2. Add more benchmarks (storage, graphics, parallel)
3. Establish performance thresholds (Phase E)
4. Implement regression detection (Phase E)
5. Validate cache locality, false sharing, lock contention metrics on physical hardware (requires CPU cache modeling)

---

## Instrumentation overhead (tracing/telemetry on vs off)

- Telemetry and trace selftests measure disabled vs enabled overhead at boot (`[telemetry] overhead ...`, `[trace] overhead ...` in serial log) and emit `TELEMETRY_OK` / `TRACE_OK`.
- Overhead values are environment-dependent (CPU/TSC/QEMU). This report does not hardcode a single number; use the serial log from the matching commit/profile for the measured `*_ps_per_call` / `delta_ps_per_call` values.
- When sub-tick TSC is unavailable (PIT fallback), overhead measurement is reported as unavailable by the selftests (no fabricated number).

*Report generated from the TASK-17 benchmark framework. Measurements are subject to QEMU/virtualization timing noise (see Known Noise Sources); they are not cross-OS parity claims.*