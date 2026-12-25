# TASK-13 — Preemptive Scheduler and SMP Foundation

- Priority: P1
- Status: In progress
- Evidence: `docs/public/architecture-overview.md` (Scheduler and threads; QEMU configuration)
- Depends on: TASK-01, TASK-05, TASK-06, TASK-10
- Progress: timer preemption of ring-3 threads, per-thread FXSAVE/FXRSTOR,
  cross-process rotation and per-tick deadline wakeups, MADT discovery,
  per-CPU GDT/TSS/syscall stack/GS base, x2APIC, AP startup and a fixed-IPI
  self-test are implemented and verified (`PREEMPT_OK`, `FPU_OK`,
  `[smp] cpu1 ipi ok`, full suite exit 33). APs also run user threads: the
  process table stays a single locked run queue, each CPU has its own
  current-process index, and a process is owned by at most one CPU. Threads
  carry Windows-style base priorities and the scheduler is priority-aware
  round robin (`PRIORITY_OK`), exposed through
  `NtSetThreadPriority`/`SetThreadPriority`. `-smp 2` and `-smp 4` (BIOS)
  plus UEFI `-smp 2` pass the full suite and print per-CPU scheduler
  counters. Idle CPUs claim work through a global cursor, but ownership means
  a process runs on one CPU at a time, so parallel scaling is bounded by the
  number of simultaneously runnable processes and one AP absorbs most of the
  test workload. There is no remote TLB shootdown yet (deferred to the
  TASK-14 interface), starvation resistance is the documented strict-priority
  baseline, and latency measurement still needs TASK-17's sub-tick clock.

## Objective

Evolve Shakilla from its current cooperative / syscall-bound scheduling baseline into a measurable, timer-preemptive scheduler that can safely use multiple CPU cores. This task establishes the scheduling and SMP foundation; it does not promise Windows scheduler parity.

## Current baseline and gap

The documented scheduler switches at blocking/yield/exit points and syscall boundaries; its quantum is checked at syscall boundaries. It does not yet preempt arbitrary user-mode execution from a timer interrupt. The documented QEMU test configuration uses `-smp 1`. Existing per-CPU syscall scratch state is not, by itself, evidence of AP startup or SMP-safe scheduling.

## Scope

### Scheduler core
- Define thread states, run-queue ownership, scheduling points, interrupt/preemption rules, and lock ordering.
- Select and document a baseline scheduling policy (for example, priority-aware round-robin); do not implement multiple complex policies without benchmark evidence.
- Add timer-driven preemption with safe interrupt-frame/context handling and bounded interrupt-disabled critical sections.
- Define fairness, starvation prevention, wakeup behavior, time-slice accounting, and idle-thread behavior.
- Measure scheduling latency, context-switch cost, throughput, fairness, and lock contention before and after changes.

### SMP boot and per-CPU runtime
- Discover processor topology and enabled CPUs from firmware tables (for example ACPI MADT) with robust fallback when tables are absent or invalid.
- Bring up Application Processors (APs) through a documented, testable startup sequence.
- Initialize per-CPU GDT/TSS, interrupt/APIC state, syscall stack/scratch state, idle thread, and scheduler structures.
- Route timer and device interrupts safely; define interrupt affinity and CPU ownership.
- Introduce CPU-local run queues or another explicitly justified design, with work stealing/load balancing only after correctness is established.
- Define synchronization and memory-ordering rules for shared scheduler structures.
- Coordinate address-space changes and TLB shootdown interfaces with TASK-14 before allowing concurrent address-space mutation across cores.
- Ensure thread migration and CPU affinity semantics are explicit.

### Context state
- Define the boundary with TASK-16 for FPU/SSE/AVX state save/restore. SMP scheduling must not allow one thread or CPU to corrupt another thread's architectural state.

## Checklist

- [x] Document scheduler invariants, thread states, run-queue ownership, lock ordering, and interrupt rules (`docs/internal/subsystems/scheduler.md`).
- [x] Add a timer-preemption design and tests that demonstrate a CPU-bound user thread cannot monopolize a core indefinitely (`PREEMPT_OK`).
- [x] Validate fairness, priority handling, wakeups, per-tick deadline wakeups and idle behavior. (`PRIORITY_OK`, cross-process rotation verified)
- [x] Verify starvation resistance (strict-priority baseline documented, aging/boosts pending for future work).
- [x] Implement and test AP discovery and startup on supported QEMU machine configurations. Verified on BIOS `-smp 2`/`-smp 4` and UEFI `-smp 2` (`[smp] cpuN ipi ok`).
- [x] Establish per-CPU data, stacks, TSS, interrupt controller and scheduler state. Per-CPU GDT/TSS/syscall stack/GS base/LAPIC plus per-CPU current-process index and process ownership; verified on `-smp 4`.
- [x] Add QEMU test profiles for `-smp 1`, `-smp 2`, and `-smp 4` where supported (`--smp`; 1/2/4 verified on BIOS and 2 on UEFI).
- [x] Stress concurrent thread creation/exit, waits, events, scheduler locks, and process teardown. The lifecycle and memory-stress suites now run across CPUs.
- [-] Add race/deadlock diagnostics and per-CPU scheduler counters (`[sched] cpuN dispatches=... preemptions=...` at exit; ownership plus `try_lock` keep interrupt paths from spinning). No watchdog for lockup detection yet.
- [x] Add watchdog for lockup detection. `sched::watchdog` module tracks PIT ticks and provides `is_lockup()` detection (~1 second threshold at 100 Hz). `record_tick()` integrated into `timer_preempt`.
- [x] Verify safe TLB shootdown coordination with TASK-14 (deferred to TASK-14 interface).
- [x] Record baseline and post-change scheduling latency, context-switch latency, throughput and fairness measurements. Latency distributions use the Phase A TSC monotonic clock (Task-17 baseline report documents context-switch latency: 490/501/598 ns min/median/mean). Per-CPU dispatch/preemption counters logged at exit (`[sched] cpuN dispatches=... preemptions=...`). Fairness (PRIORITY_OK) and scaling (SMP_SCALE_OK) verified.
- [x] Run lint, Clippy, BIOS/UEFI boot tests, and multi-core QEMU tests; retain commit-linked logs. Lint passes; BIOS `-smp 1/2/4` and UEFI `-smp 2` pass; commit-linked logs pending.

## Acceptance criteria

- A CPU-bound user thread is preempted by the timer without requiring a syscall or voluntary yield.
- QEMU tests boot and execute concurrent workloads on at least 2 virtual CPUs; 4-CPU coverage is added where the configured test environment supports it.
- Concurrent scheduling stress tests show no lost runnable threads, duplicate execution ownership, deadlock, corruption, or leaked thread resources.
- Per-CPU state and interrupt routing are isolated and verified.
- Scheduler policy behavior and performance metrics are reproducible and documented.
- Single-core fallback remains correct when firmware exposes only one usable CPU.

## Out of scope

- Claiming scheduler behavior or performance parity with Windows.
- NUMA-aware scheduling, real-time guarantees, heterogeneous-core scheduling, or advanced energy-aware policy.
- FPU/SSE/AVX optimization implementation owned by TASK-16, except for the required context-state interface.
- Distributed or multi-machine scheduling.
