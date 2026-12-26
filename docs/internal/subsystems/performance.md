# Performance Measurement (TASK-17)

This note defines the TASK-17 measurement contract and documents the Phase A
monotonic clock. Phases B-F (bounded counters, trace ring, benchmark runner,
environment envelope, regression handling and final acceptance evidence) are
defined in the
[TASK-17 task document](../in-progress/TASK-17-performance-telemetry-and-benchmark-framework.md)
and are not implemented yet. Nothing here claims an optimization or a
cross-OS comparison.

## Module map (Phase A)

| Path | Responsibility |
| --- | --- |
| `kernel/src/perf/mod.rs` | Performance module entry point |
| `kernel/src/perf/clock/mod.rs` | Public `init`/`info`/`now_ns` API, active source state, publication and monotonic conversion |
| `kernel/src/perf/clock/calibration.rs` | CPUID TSC probe, 64-tick PIT calibration, interrupt-state save/restore and tick-edge waiting |
| `kernel/src/perf/clock/selftest.rs` | Monotonicity, PIT coherence, forced PIT fallback checks and `[clock]` serial lines |
| `kernel/src/arch/interrupts.rs` | PIT constants (`PIT_HZ`, `PIT_INPUT_HZ`, `PIT_DIVISOR`), 100 Hz IRQ0 tick counter `TICKS` |
| `kernel/src/bench.rs` | Existing raw-TSC microbenchmark harness (absorbed in Phase C; unchanged by Phase A) |
| `kernel/src/bench/storage/` | TASK-18 virtio-blk storage workload runner (sequential/random read/write, sync vs async queue depths); emits serial `[bench] storage ...` lines and `STORAGE_BENCHMARK_OK` |

`perf::clock::init` runs on the bootstrap processor in `kernel_main`
immediately after the IDT and 8259 PIC/PIT are programmed, before the frame
allocator, heap or SMP bring-up. The existing 100 Hz PIT IRQ is only used to
drive calibration and the fallback; interrupts are enabled only around `hlt`
inside the wait helper and the caller's original IF state is restored
(`IF=0` during early boot remains clear afterwards).

## Metric schema version 1

The JSON result document produced in Phases C/D uses `"schema_version": 1`.
Breaking shape changes require incrementing the version; a phase cannot
silently change the meaning or unit of an existing field. The host-side
envelope and serializer do not exist yet; this section is the normative
contract they must implement.

### Value envelope and unavailable values

A measured or optional value uses one of two shapes:

```json
{"status": "ok", "value": 4195718378}
```

```json
{"status": "unavailable", "reason": "no GPU driver", "blocked_by": "TASK-19"}
```

- `status` is `"ok"` or `"unavailable"`.
- `"unavailable"` requires a non-empty `reason`; `blocked_by` is included
  when an owning task gates the data and omitted otherwise.
- A missing, unmeasured, unsupported or gated value is **never** encoded as
  `0`, `null`, an empty string, a guessed default or an omitted metric. The
  metric still appears in the result with an explicit unavailable entry.
- The reason says why the value is missing, not an inferred estimate.

Metric records embed the `status` and `value`/`reason`/`blocked_by` fields
directly alongside their identity fields (as in the example below). Optional
nested metadata blocks use the full envelope object instead.

### Metric record

Each entry in the `metrics` array has:

| Field | Contract |
| --- | --- |
| `name` | Stable dotted identifier, for example `scheduler.context_switch` or `macrobench.gpu_frame_time` |
| `unit` | Explicit unit string from the table below, required even when unavailable |
| `scope` | `"global"` or `"per_cpu"` |
| `cpu` | Logical CPU index for a concrete per-CPU metric; omitted for global metrics |
| `status` | Value envelope status (`"ok"` or `"unavailable"`) |
| `value` | Present only when `status` is `"ok"`; scalar or distribution payload |
| `reason` / `blocked_by` | Present only when `status` is `"unavailable"` |

Illustrative schema shape (the numbers are examples, not baseline evidence):

```json
{
  "schema_version": 1,
  "metrics": [
    {
      "name": "fastmem.zero_4k",
      "unit": "cycles",
      "scope": "global",
      "status": "ok",
      "value": {"samples": 15, "min": 13020, "median": 13188, "mean": 13230, "max": 13566}
    },
    {
      "name": "macrobench.gpu_frame_time",
      "unit": "ns",
      "scope": "global",
      "status": "unavailable",
      "reason": "no GPU driver",
      "blocked_by": "TASK-19"
    }
  ]
}
```

### Units

| Unit | Meaning |
| --- | --- |
| `ns` | Monotonic nanoseconds from the active clock (see clock metadata) |
| `cycles` | Raw TSC cycles; only comparable with a calibrated TSC frequency |
| `count` | Non-negative event or object count |
| `events` | Trace or telemetry event count |
| `bytes` | Byte quantity |
| `frames` | Page or video frame count |
| `ops/s`, `bytes/s`, `frames/s` | Rates derived from an explicit interval and count |

No metric unit is inferred from its name. Counts, bytes and cycle values are
integers; rates and durations may be integers or finite non-negative
floating-point numbers. Durations in nanoseconds must record the clock source,
resolution and fallback flag alongside them. The static ABI (`crates/abi`) is
unchanged by Phase A; user-mode `NtQueryPerformanceCounter` still returns its
existing 10 MHz virtual PIT-derived value and is not the new kernel clock.

### Counter ownership, read/reset and overflow

These rules bind Phase B counters and trace records:

- **Ownership.** A per-CPU counter is written only by its owning logical CPU
  and never by remote CPUs; per-CPU blocks are cache-line separated. Global
  counters have one documented owner (a single writer or an atomic
  read-modify-write operation). Ownership is recorded in the metric metadata,
  never guessed during aggregation. An aggregate across CPUs is an explicit
  operation that labels the snapshot as an aggregate, not a counter instance.
- **Context.** IRQ-context updates touch only counters owned by the
  interrupted CPU and never take a contended sleeping lock. The Phase A clock
  is lock-free and safe to read from IRQ and normal kernel context after
  `init`.
- **Read and reset.** Reads and snapshots are non-destructive: reading a
  counter never resets it. Reset, when offered for a metric, is explicit,
  names its scope (per CPU or global) and is performed only when updates to
  that counter are quiescent; otherwise it uses an atomic exchange whose
  in-flight semantics are documented for that metric. The monotonic clock is
  never reset. `now_ns()` returns `0` before `init` as an API sentinel, not a
  valid measurement; measurements begin only after `init` succeeds.
- **Overflow.** Counters and converted clock values saturate at their maximum
  rather than wrapping backwards; if a saturating counter is exposed, the
  result indicates saturation. The 64-bit nanosecond clock saturates at
  `u64::MAX` (about 584 years). Raw TSC cycle deltas use wrapping 64-bit
  subtraction of the hardware counter, and the PIT fallback tick delta uses
  wrapping subtraction before saturating conversion; a monotonicity failure
  in the self-test makes the source unusable instead of producing a negative
  duration. Trace rings (Phase B) must report dropped events through an
  explicit loss/drop counter whenever capacity is exceeded instead of
  silently overwriting events without accounting.

### Sampling overhead

Phase A fixes the observation path only: `now_ns()` performs an ordered TSC
read (`lfence; rdtsc`) plus integer conversion, or an atomic tick load plus
multiply on the PIT fallback; it allocates nothing, takes no lock and never
emits serial output. Telemetry counters and trace events must be disabled by
default (`off`), be bounded and allocation-free on the sampling path, and
their enabled-versus-disabled overhead must be measured with the Phase A
clock in Phase B. Result documents must carry the sample count, warm-up and
overhead metadata from the runner (Phase C) instead of assuming overhead is
zero.

## Clock sources

`perf::clock` exposes `init() -> Result<ClockInfo, ClockError>`,
`info() -> Option<ClockInfo>` and `now_ns() -> u64`. `ClockInfo` reports
`source`, `fallback`, `frequency_hz`, `resolution_ns`, `accuracy_ppm`,
`invariant_tsc`, `calibration_ticks` and `sub_tick_available()`.

| Source | Used when | Resolution | Accuracy metadata | Sub-tick |
| --- | --- | --- | --- | --- |
| `tsc` primary | CPUID reports TSC (`CPUID.1:EDX[4]`) and calibration/coherence checks pass | `ceil(1e9 / frequency_hz)` ns (1 ns on the observed QEMU TSC) | Calibration edge bound relative to the PIT tick timebase; PIT crystal accuracy unavailable | Available |
| `pit` fallback | TSC absent, calibration fails or a TSC check fails; also the always-run forced-fallback self-test | 10,000,000 ns (10 ms) | `unavailable` (no externally calibrated reference) | Unavailable |

### Primary TSC selection

1. Probe CPUID leaf 1 EDX bit 4 for TSC presence. Probe
   `CPUID.80000007H:EDX[8]` for the invariant/nonstop TSC bit only when the
   extended maximum leaf reaches `0x80000007`; record `true`, `false` or
   `unavailable` (leaf not reported) in `ClockInfo.invariant_tsc`.
2. Calibrate over 64 PIT ticks (640 ms nominal) using the exact programmed
   divisor ratio: frequency = `delta_tsc * 1_193_182 / (64 * 11_931)`.
   The 1,193,182 Hz PIT input and divisor 11,931 give a 100.0069 Hz tick, so
   using the tick count as exactly 100 Hz would add a ~69 ppm bias. The
   frequency must land in 1 MHz..1 THz. `resolution_ns` is the ceiling of
   `1e9 / frequency_hz`; `accuracy_ppm` is the conservative one-tick-edge
   bound `1_000_000 / 64 = 15,625` ppm relative to the PIT tick timebase.
   It explicitly excludes PIT crystal tolerance and virtualized TSC scaling.
3. Run 64 consecutive monotonic reads and require non-decreasing values.
4. Run an 8-tick (80 ms nominal) PIT-coherence window: the clock delta must
   be within 5% of the nominal tick interval, and the observed residual is
   logged as `coherence_error_ppm`.
5. If any step fails, select the PIT fallback, log `fallback=true` with a
   `fallback_reason`, and continue boot. The invariant/nonstop bit is
   recorded as metadata, not used as a hard rejection: QEMU TCG reports the
   bit clear while its TSC is stable enough to pass the selftests. On
   hardware where the bit is false, the boot selftests are the only
   validation and cross-CPU invariance is not guaranteed.

`ClockInfo.accuracy_ppm` is not an absolute wall-clock traceability claim.
The PIT input frequency is a nominal crystal value, and QEMU virtual time is
not physical hardware time. A result must record the active metadata.

### Forced PIT fallback self-test

Every boot also constructs an independent PIT-backed clock candidate without
replacing the active clock, and checks it:

- metadata: `source=pit`, `fallback=true`, `resolution_ns=10000000`,
  `sub_tick=false`, and frequency/accuracy/invariant/calibration fields are
  unavailable;
- 64 monotonic reads;
- one PIT-tick coherence window with exact equality: the fallback advances in
  exact 10 ms steps and reports zero coherence residual.

The log lines are emitted in this form (values vary by environment):

```text
[clock] active source=tsc fallback=false resolution_ns=1 sub_tick=true coherence_error_ppm=1618 frequency_hz=4195718378 accuracy_ppm=15625 invariant_tsc=false calibration_ticks=64
[clock] forced_fallback source=pit fallback=true resolution_ns=10000000 sub_tick=false coherence_error_ppm=0 frequency_hz=unavailable accuracy_ppm=unavailable invariant_tsc=unavailable calibration_ticks=unavailable
CLOCK_OK
CLOCK_FALLBACK_OK
```

`CLOCK_OK` and `CLOCK_FALLBACK_OK` are required `xtask test` markers;
`CLOCK_FAIL <error>` and `INIT FAILED` reject the run. `CLOCK_OK` means the
selected clock passed its checks (whether `tsc` or the active `pit`
fallback); `CLOCK_FALLBACK_OK` means the forced-run PIT checks passed.

### What is unavailable on the PIT fallback

With the fallback active, `now_ns()` changes only once per 10 ms tick, so any
interval shorter than 10 ms is unmeasurable: sub-tick syscall/context-switch
latency, individual memory fill/copy or allocation costs, page-fault service
latency, spinlock acquisition, scheduler preemption latency and trace-event
spacing below 10 ms cannot be resolved. Such metrics must be reported as
`unavailable` with a fallback reason (or measured only when TSC is active)
rather than reported as zero, rounded to a tick or multiplied into a fake
sub-millisecond value. Tick-aligned durations, boot milestones, whole
workload durations and multi-tick throughput remain measurable at 10 ms
resolution. Phase A does not switch the existing user-visible
`NtQueryPerformanceCounter` from its 10 ms PIT basis to this clock.

## Privilege boundary

- The clock and future telemetry are kernel-internal. Phase A adds no syscall,
  no shared user page and no user-mode read path for privileged metrics.
- Telemetry and tracing stay disabled by default (Phase B); enabling them is a
  privileged kernel decision, never a user-controllable switch.
- Serial diagnostics (`[clock]`, markers) go to the kernel console only.
- Exposing counters or timestamps through the NT/Win32 ABI later requires an
  explicit task decision, documented API semantics and validation; it is out
  of scope for Phase A.

## Storage I/O benchmark (TASK-18, bounded)

The benchmark framework now includes a virtio-blk storage workload runner
(kernel/src/bench/storage/) gated by BLOCK_IO_OK and
STORAGE_BENCHMARK_OK. It measures sequential/random read/write on a fixed
16-sector QEMU virtio-blk scratch region (512-byte requests, 4 warmup + 32 timed
ops/run) in sync mode and async queue depths 1/4/16.

This is not a storage subsystem completion claim: no flush/durability proof, no
block cache/read-ahead/write-back, no FAT/volume integration, no AHCI/NVMe async
benchmark, no mixed workload, and QEMU TCG numbers are noisy single-run snapshots.
See docs/public/reports/2026-12-26-TASK-18-storage-io-report.md.
