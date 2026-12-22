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
7. TASK-06: process, thread, and handle lifecycle semantics (implemented and verified; awaiting PR review and merge).

## Next — capability contracts and subsystem validation

8. TASK-03: establish the Windows compatibility contract, workload register, and conformance matrix.
9. TASK-07: design a VFS and writable-storage foundation.
10. TASK-09: validate USB controller and device-class behavior.
11. TASK-11: establish a gated, traceable release process.
12. TASK-12: maintain a project status and evidence dashboard.
13. TASK-22: define the default-app contract and register the four supplied third-party apps as default-app candidates (ArtCraft Launcher v0.21.0, the ArtCraft Crafting Apps suite, RSCode v1.151.0.4, WinRust v0.8.8). The planning phase can start immediately; execution is gated on the windowing/GUI layer (TASK-23), the graphics pipeline (TASK-19), deterministic input (TASK-08), filesystem (TASK-07), the compat contract (TASK-03) and the workload-register evidence stages.

## Later — scalable OS and hardware capabilities

14. TASK-14: mature virtual-memory regions, page-fault handling, allocator strategy, accounting and reclamation.
15. TASK-13: add timer-driven preemption, AP startup, per-CPU scheduling and verified SMP execution.
16. TASK-15: establish a driver framework and staged support matrix for storage, networking, USB, display, printers/scanners and other selected devices (audio, camera/video, game controllers, fingerprint/biometric readers, smart-card readers, YubiKey-class security tokens, thermal/power monitoring).
17. TASK-16: add CPUID-based CPU feature detection, correct FPU/SIMD context handling, cache-local optimizations and measured CPU acceleration.
18. TASK-17: establish common performance telemetry, monotonic timing contracts and reproducible benchmark reporting. This can progress alongside TASK-13 through TASK-16 and becomes the evidence foundation for later optimization.
19. TASK-18: optimize persistent block I/O through bounded asynchronous queues, measured caching/read-ahead and device-aware dispatch.
20. TASK-19: build a software rendering/composition baseline and then accelerate a selected virtual or physical GPU target through TASK-15's driver interface.
21. TASK-23: define and build the windowing/GUI layer — window system, compositing, events and input, the primary gate for default apps (TASK-22) and the tasks that follow it.
22. TASK-20: provide a bounded CPU parallel-compute runtime with task dependencies and measured multicore scaling, without duplicating TASK-13's kernel scheduler. Gated on TASK-23.
23. TASK-21: introduce an adaptive performance manager that selects safe, deterministic subsystem policies from telemetry and rolls back regressions. Gated on TASK-23.
24. TASK-24: define and build the security and identity foundation — secure/measured boot, kernel hardening beyond the PE/syscall boundary, address-space randomization and credential/identity management — without claiming general Windows security parity.
25. TASK-25: close the documented-but-undone Windows compatibility surface with no existing task: mutexes/semaphores, userland timers, time/date/calendar, IPC (pipes, mailslots, memory-mapped files), the persistent Windows registry, and explicit decisions on fibers/APCs and the app-layer print/scan and audio/speech surfaces.

The ordering is deliberate: memory invariants precede VM expansion; process/thread
lifecycle precedes SMP scheduling; driver validation feeds the general driver
framework; CPU acceleration follows safe memory and SMP foundations. TASK-17
should be developed in parallel where possible so optimization decisions have
comparable measurements. TASK-18 through TASK-20 depend on their underlying
filesystem, device, memory, scheduler and CPU foundations. TASK-21 comes last in
the performance cluster because adaptive control without stable metrics and
bounded subsystem interfaces would be guesswork and could reduce reliability or
performance. TASK-24 and TASK-25 are independent foundation contracts placed
after the performance cluster: TASK-24 (security and identity) depends on the
foundation tasks, and TASK-25 (Windows compatibility surface gaps) depends on the
compatibility contract, filesystem and process foundations.

## Further capability tracks

- Broaden PE loader coverage (TLS callbacks, forwarded exports, delay imports, API sets) with separate design and conformance tasks.
- Expand NT/Win32 APIs incrementally, driven by real application import traces and compatibility tests.
- Select small, representative third-party PE workloads only after import and runtime-dependency analysis; advance them through the workload register's evidence stages.
- Add persistent filesystem capabilities before attempting broad installer/application support.
- Add additional hardware support only with QEMU or physical-device validation.
- Networking, audio, power management, a full desktop shell, 3D APIs and GPU compute require separate device/API scopes and end-to-end evidence; they are not silently implied by TASK-15 or TASK-19.

## Non-goals for the current milestone

- Claiming general Windows application compatibility.
- Claiming NTFS, registry, GUI, networking, audio, GPU acceleration, SMP, or broad USB/device support without end-to-end evidence.
- Claiming scheduler, VM, driver or CPU acceleration parity with Windows based solely on a feature being present.
- Treating source-file presence, compilation, successful PE mapping, or a single hello-world executable as proof of subsystem completeness.
- Treating external reference projects as Shakilla dependencies or as evidence that they run on Shakilla.
- Assuming an arbitrary single-threaded application can be parallelized without task decomposition or application/runtime cooperation.
- Assuming more cores, queues, caches or SIMD instructions improve every workload.

## Status and evidence

See [active task checklists](in-progress/README.md), [internal audits](audit/README.md), and the [application compatibility workload register](application-compatibility-workloads.md). Task completion requires the acceptance criteria and evidence described in each task. All TASK-17 through TASK-25 entries are planning scope and remain Not started until implementation and verification are complete.
