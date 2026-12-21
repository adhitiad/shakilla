# TASK-13 — Preemptive Scheduler and SMP Foundation

- Priority: P1
- Status: Not started
- Evidence: `docs/public/architecture-overview.md` (Scheduler and threads; QEMU configuration)
- Depends on: TASK-01, TASK-05, TASK-06, TASK-10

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

- [ ] Document scheduler invariants, thread states, run-queue ownership, lock ordering, and interrupt rules.
- [ ] Add a timer-preemption design and tests that demonstrate a CPU-bound user thread cannot monopolize a core indefinitely.
- [ ] Validate fairness, priority handling, wakeups, timeouts, starvation resistance, and idle behavior.
- [ ] Implement and test AP discovery and startup on supported QEMU machine configurations.
- [ ] Establish per-CPU data, stacks, TSS, interrupt controller and scheduler state.
- [ ] Add QEMU test profiles for `-smp 1`, `-smp 2`, and `-smp 4` where supported.
- [ ] Stress concurrent thread creation/exit, waits, events, scheduler locks, and process teardown.
- [ ] Add race/deadlock diagnostics and per-CPU scheduler counters.
- [ ] Verify safe TLB shootdown coordination with TASK-14 before enabling multi-core address-space mutations.
- [ ] Record baseline and post-change scheduling latency, context-switch latency, throughput and fairness measurements.
- [ ] Run lint, Clippy, BIOS/UEFI boot tests, and multi-core QEMU tests; retain commit-linked logs.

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
