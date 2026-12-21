# TASK-21 — Adaptive Performance Manager

- Priority: P2
- Status: Not started
- Depends on: TASK-13, TASK-14, TASK-15, TASK-16, TASK-17, TASK-18, TASK-19, TASK-20

## Objective

Coordinate validated performance controls across scheduling, memory, storage, graphics and CPU-parallel execution. Detect workload and resource pressure, select bounded policies automatically, measure the outcome and revert a policy when it causes regressions.

This task is an orchestration and policy layer. It is not a replacement for subsystem correctness, hardware drivers or benchmark evidence.

## Current baseline and gap

Shakilla does not yet document a cross-subsystem policy controller with consistent telemetry and safe control interfaces. The required prerequisites are owned by TASK-13 through TASK-20. Until those subsystems expose validated metrics and bounded controls, automatic tuning would be guesswork and could destabilize the kernel.

## Scope

### Control architecture
- Define a narrow policy interface for each subsystem. The controller may request documented policy changes but must not directly mutate page tables, interrupt state, device registers or scheduler internals.
- Keep privileged enforcement in the owning kernel subsystem; validate all requests and reject out-of-range or unsupported controls.
- Separate telemetry collection, workload classification, policy decision, application and outcome evaluation.
- Begin with deterministic rule-based policies. Machine-learning inference is not a prerequisite and must not run in interrupt context or block critical kernel paths.
- Define a safe static default that works on one CPU, with limited RAM, and without storage/GPU acceleration.

### Workload and resource policies
- Define workload classes using observable behavior rather than executable names or assumptions: latency-sensitive/interactive, throughput-oriented, sequential I/O, random I/O, memory-intensive and parallel compute.
- Support three user-visible policy profiles: Balanced, Performance and Efficiency, plus an Adaptive mode that changes bounded subsystem settings based on measured conditions.
- Define CPU scheduling hints, memory-reclaim thresholds, storage queue/read-ahead hints and graphics presentation hints only where their owning tasks expose a supported control.
- Respect thermal/power signals only when TASK-15 provides trustworthy device data; absence of sensors must not be interpreted as a safe temperature.
- Prevent starvation, priority inversion, unbounded queue growth, cache thrashing and excessive background work.

### Stability and explainability
- Use hysteresis, cooldowns and minimum observation windows to avoid rapid policy oscillation.
- Apply one policy change at a time where possible and attribute the resulting metric changes.
- Define rollback conditions and retain the last known safe policy.
- Expose a compact reason record: observed metric, selected rule, requested change, expected effect and measured outcome.
- Permit users/admins to pin a manual profile or disable adaptive behavior. Manual safety limits cannot be overridden.
- Keep telemetry access protected and bounded; do not leak other processes' data to unprivileged clients.

## Checklist

- [ ] Document policy interfaces, ownership boundaries and safety invariants for each subsystem.
- [ ] Define versioned policy profiles and safe defaults for single-core/no-GPU/no-persistent-storage configurations.
- [ ] Implement workload classification from TASK-17 metrics with confidence and unknown/ambiguous states.
- [ ] Implement deterministic rule evaluation, hysteresis, cooldown and per-change audit records.
- [ ] Integrate only controls that are implemented and validated by TASK-13 through TASK-20.
- [ ] Add explicit request validation, permission checks, rate limits and safe rejection paths.
- [ ] Add rollback on performance regression, resource pressure, timeout or subsystem fault.
- [ ] Test Balanced, Performance, Efficiency and Adaptive profiles under mixed interactive, I/O and compute workloads.
- [ ] Verify fairness, responsiveness, data integrity, memory safety and bounded resource usage in every profile.
- [ ] Measure controller overhead and verify it does not erase the gains it targets.
- [ ] Document manual override, disable switch, reset-to-safe-default and policy explanation interfaces.

## Acceptance criteria

- The controller changes only documented subsystem knobs and cannot bypass the owning subsystem's safety checks.
- Adaptive decisions are reproducible from recorded telemetry and rule versions.
- Hysteresis/cooldown prevents policy thrashing, and every applied change can be traced and rolled back.
- Balanced, Performance, Efficiency and Adaptive profiles pass the same correctness and safety suite.
- At least one mixed workload shows a repeatable improvement over the static baseline without unacceptable fairness, latency, integrity or resource regressions.
- The controller has a tested disable path and a safe fallback when metrics or hardware capabilities are unavailable.

## Out of scope

- Self-modifying kernel policies, unrestricted AI control or online model training.
- Making the system faster on every workload or hardware configuration.
- Automatic overclocking, voltage changes, firmware modification or unsafe thermal/power control.
- Claiming superiority over Windows or Linux without comparable, independently repeatable benchmarks.
- Replacing the scheduler, virtual-memory manager, device drivers, graphics pipeline or compute runtime.
