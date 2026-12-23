# TASK-20 — Parallel Compute Runtime

- Priority: P2
- Status: Not started
- Depends on: TASK-13, TASK-14, TASK-16, TASK-17

## Objective

Provide a safe, measurable runtime for dividing independent CPU work across available cores. Expose bounded task execution and data-dependency semantics without duplicating the kernel scheduler or promising linear scaling.

## Current baseline and gap

TASK-13 owns kernel thread scheduling, timer preemption, AP startup, per-CPU state and CPU load balancing. TASK-16 owns CPU feature discovery, FPU/SIMD context safety and measured CPU kernels. The current public architecture documents user-thread creation and cooperative/syscall-bound scheduling, but does not establish a general parallel task runtime, work-stealing policy, task graph or multicore performance evidence.

## Scope

### Task and graph model
- Define lightweight work-item/task states, completion, dependencies, cancellation and bounded submission.
- Provide a task-graph representation for independent and dependent operations, with cycle detection and deterministic error propagation.
- Define ownership/lifetime for input/output buffers and prevent tasks from accessing released or unmapped memory.
- Add back-pressure and queue limits; never permit unbounded task creation to exhaust kernel memory.
- Separate task-runtime abstractions from kernel thread objects and scheduling internals.

### CPU execution
- Use a bounded worker pool backed by TASK-13's supported thread/scheduler primitives.
- Size the worker pool against the detected logical-core/thread count from TASK-16 (one worker per logical core by default, with an explicit cap); do not hardcode a core count.
- Begin with a global bounded queue; introduce per-core queues or work stealing only after metrics demonstrate contention and TASK-13 defines safe affinity/migration interfaces.
- Respect CPU capabilities and scalar/SIMD dispatch contracts from TASK-16.
- Provide single-core and restricted-feature fallbacks.
- Define synchronization primitives, atomics, barriers and completion notification with explicit memory-ordering rules.
- Support cancellation and cooperative checkpoints without assuming arbitrary kernel code can be safely interrupted.

### Validation and performance
- Add correctness tests for dependencies, ordering constraints, cancellation, queue saturation, worker failure and teardown.
- Test deterministic single-core behavior before multicore execution.
- Measure speedup, parallel efficiency, queue wait, contention, CPU utilization and memory bandwidth through TASK-17.
- Include workloads that do not scale to demonstrate and document overhead; avoid interpreting core count as guaranteed speedup.

## Checklist

- [ ] Document task states, graph invariants, queue limits, buffer ownership and cancellation semantics.
- [ ] Define a stable API boundary between task runtime and kernel scheduler.
- [ ] Implement a bounded single-core execution path and correctness tests.
- [ ] Integrate a bounded worker pool with TASK-13 thread lifecycle and failure handling.
- [ ] Add graph dependency validation, cycle detection and deterministic error propagation.
- [ ] Add cancellation, back-pressure, shutdown and worker-replacement tests.
- [ ] Add a bounded single-core execution path first, then integrate a bounded worker pool sized against the detected logical-core/thread count from TASK-16 (one worker per logical core by default, capped); introduce per-core queues or work stealing only after affinity/migration behavior is verified.
- [ ] Dispatch scalar/SIMD kernels only through TASK-16's safe capability interface.
- [ ] Test on QEMU -smp 1 and supported multi-CPU profiles, plus named physical hardware when available.
- [ ] Benchmark serial baseline, parallel speedup, efficiency and contention through TASK-17.
- [ ] Document workloads that are not parallelized or do not benefit from parallelism.

## Acceptance criteria

- Task submission is bounded, dependency cycles are rejected and completion/error/cancellation semantics are tested.
- The runtime preserves buffer and address-space safety through task completion and cancellation.
- Single-core fallback is correct and independent from SMP availability.
- Multicore execution passes concurrency/stress tests on a supported multi-CPU test profile.
- Performance reports compare serial and parallel executions of the same workload and include overhead and scaling limits.

## Out of scope

- Replacing TASK-13's kernel scheduler or implementing a second CPU load balancer.
- Claiming all applications or workloads can be parallelized automatically.
- GPU compute and accelerator APIs; TASK-19 is graphics-focused and a separate compute-device project will be required.
- Distributed/multi-host task execution.
