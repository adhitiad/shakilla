# Shakilla Engineering Roadmap

This roadmap is a planning document, not a statement that listed work is implemented.

## Product direction

Shakilla's product is a standalone x86_64 operating system written in Rust. The
Windows-compatible user-mode environment is a compatibility subsystem inside
that OS. Third-party Windows applications are validation workloads: they help
measure the OS's real executable, ABI, process, memory, filesystem, and device
support. They are not required OS components and are not considered supported
until the workload register contains execution evidence.

The goal is not to claim that arbitrary Windows applications work. The goal is
to expand the supported application set through specific, reproducible tests,
with every compatibility statement bounded by the binary, APIs, scenarios, and
environment actually verified.

## Now — restore trustworthy foundations

1. TASK-01: restore BIOS/UEFI CI boot tests and diagnostics.
2. TASK-02: repair internal documentation navigation and roadmap integrity.
3. TASK-08: make input and QEMU test injection deterministic.
4. TASK-05: audit syscall/user-memory boundaries.
5. TASK-04: harden PE parsing and loading.
6. TASK-10: validate memory-management invariants.
7. TASK-06: define process, thread, and handle lifecycle semantics.

## Next — capability contracts and subsystem validation

8. TASK-03: establish the Windows compatibility contract, workload register, and conformance matrix.
9. TASK-07: design a VFS and writable-storage foundation.
10. TASK-09: validate USB controller and device-class behavior.
11. TASK-11: establish a gated, traceable release process.
12. TASK-12: maintain a project status and evidence dashboard.

## Later — scalable OS and hardware capabilities

13. TASK-14: mature virtual-memory regions, page-fault handling, allocator strategy, accounting and reclamation.
14. TASK-13: add timer-driven preemption, AP startup, per-CPU scheduling and verified SMP execution.
15. TASK-15: establish a driver framework and staged support matrix for storage, networking, USB, display and other selected devices.
16. TASK-16: add CPUID-based CPU feature detection, correct FPU/SIMD context handling, cache-local optimizations and measured CPU acceleration.

The ordering is deliberate: memory invariants precede VM expansion; process/thread lifecycle precedes SMP scheduling; driver validation feeds the general driver framework; CPU acceleration follows safe memory and SMP foundations.

- Broaden PE loader coverage (TLS callbacks, forwarded exports, delay imports, API sets) with separate design and conformance tasks.
- Expand NT/Win32 APIs incrementally, driven by real application import traces and compatibility tests.
- Select small, representative third-party PE workloads only after import and runtime-dependency analysis; advance them through the workload register's evidence stages.
- Add persistent filesystem capabilities before attempting broad installer/application support.
- Add additional hardware support only with QEMU or physical-device validation.
- Consider GUI, networking, audio, GPU acceleration, and production-grade process isolation only through separately scoped driver/runtime tasks. TASK-13 to TASK-16 provide the initial scheduler, memory, driver and CPU-optimization programs.

## Non-goals for the current milestone

- Claiming general Windows application compatibility.
- Claiming NTFS, registry, GUI, networking, audio, GPU acceleration, SMP, or broad USB/device support without end-to-end evidence.
- Claiming scheduler, VM, driver or CPU acceleration parity with Windows based solely on a feature being present.
- Treating source-file presence, compilation, successful PE mapping, or a single hello-world executable as proof of subsystem completeness.
- Treating external reference projects as Shakilla dependencies or as evidence that they run on Shakilla.

## Status and evidence

See [active task checklists](in-progress/README.md), [internal audits](audit/README.md), and the [application compatibility workload register](application-compatibility-workloads.md). Task completion requires the acceptance criteria and evidence described in each task.
