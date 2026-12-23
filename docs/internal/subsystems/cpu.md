# CPU Capability, FPU Context and Fast Memory

CPU-side performance work: what each processor can do, how the running
thread's floating-point state is preserved, and how the hottest memory
routines are dispatched. GPU/display acceleration is not part of this
subsystem (TASK-15/TASK-19).

## Module map

| Path | Responsibility |
| --- | --- |
| `kernel/src/arch/cpu/mod.rs` | Per-CPU capability registry, topology views, boot summary |
| `kernel/src/arch/cpu/probe.rs` | CPUID probe aggregation, vendor, family/model, XSAVE state |
| `kernel/src/arch/cpu/probe/features.rs` | Feature enum/bit set, usable-now gating |
| `kernel/src/arch/cpu/probe/topology.rs` | SMT/core topology from 0x1F/0xB, AMD 0x8000001E, CPUID.1 fallback |
| `kernel/src/arch/cpu/probe/cache.rs` | Cache geometry from leaf 4, AMD 0x8000001D or legacy leaves |
| `kernel/src/arch/fpu.rs` | FXSAVE/FXRSTOR helpers and FPU context policy |
| `kernel/src/memory/fastmem/` | Scalar/SSE2/ERMS fill and copy with runtime dispatch |
| `kernel/src/bench.rs` | Minimal TSC microbenchmark harness (TASK-17 will absorb it) |

## Invariants

- Each logical CPU writes its capability slot exactly once during bring-up
  and publishes it with a Release store; readers use an Acquire load and get
  a `Copy` snapshot. There is no lock on the query path.
- A feature bit means "safe to use now", not "silicon has it": AVX-family
  bits additionally require `CR4.OSXSAVE` and the matching XCR0 bits.
  `arch::cpu::has` returns `false` for an unreported CPU so scalar fallbacks
  stay authoritative.
- Core ids exposed to the scheduler are system-wide (derived from the APIC
  id), never package-relative. AMD's `0x8000001E` compute-unit id is only
  trusted for SMT width because QEMU TCG reports it statically.
- FPU switching is eager: FXSAVE on switch-out, FXRSTOR on switch-in, with
  CR0.TS never set. There is no lazy `#NM` ownership protocol to race.
- The kernel is soft-float and must not execute SSE while user FPU state is
  live. `fastmem`'s SSE2 variants save and restore XMM0 for this reason.
- `CR4.OSXSAVE` must stay clear until the per-thread area is an XSAVE area
  sized for the enabled XCR0 with correct `XSTATE_BV` initialization.
- Fast-memory dispatch is decided once per boot from CPU 0's record and
  cached; concurrent first calls compute the same value, so the store is
  idempotent. Callers must run after `arch::enable_sse`.

## Verification markers

`CPU_INFO_OK`, `FASTMEM_OK`, `BENCH_SELFTEST_OK`, `FPU_OK`, `SMP_SCALE_OK`;
with `--smp N`, `xtask test` also requires a `[cpuN]` block per started AP.

## Known limitations

- Fast-memory dispatch uses CPU 0's capability record; heterogeneous CPU
  capabilities are not expected on x86_64 but are not handled per CPU.
- XSAVE/AVX is gated but not enabled: there is no measured AVX consumer yet.
- QEMU TCG does not model caches, so cache-locality and false-sharing
  improvements are structural only until measured on physical hardware.
- A process runs on at most one CPU at a time (`ProcessState.owner`), so
  intra-process thread scaling is ~1.0 on SMP; that policy belongs to
  TASK-13.
- The benchmark harness has no TSC calibration, machine-readable output or
  regression bands; those are TASK-17.
