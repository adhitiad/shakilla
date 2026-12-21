# Shakilla Engineering Roadmap

This roadmap is a planning document, not a statement that listed work is implemented.

## Now — restore trustworthy foundations

1. TASK-01: restore BIOS/UEFI CI boot tests and diagnostics.
2. TASK-02: repair internal documentation navigation and roadmap integrity.
3. TASK-08: make input and QEMU test injection deterministic.
4. TASK-05: audit syscall/user-memory boundaries.
5. TASK-04: harden PE parsing and loading.
6. TASK-10: validate memory-management invariants.
7. TASK-06: define process, thread, and handle lifecycle semantics.

## Next — capability contracts and subsystem validation

8. TASK-03: establish the Windows compatibility contract and conformance matrix.
9. TASK-07: design a VFS and writable-storage foundation.
10. TASK-09: validate USB controller and device-class behavior.
11. TASK-11: establish a gated, traceable release process.
12. TASK-12: maintain a project status and evidence dashboard.

## Later — only after foundations are verified

- Broaden PE loader coverage (TLS callbacks, forwarded exports, delay imports, API sets) with separate design and conformance tasks.
- Expand NT/Win32 APIs incrementally, driven by real application import traces and compatibility tests.
- Add persistent filesystem capabilities before attempting broad installer/application support.
- Add additional hardware support only with QEMU or physical-device validation.
- Consider GUI, networking, audio, SMP, and production-grade process isolation as separately scoped engineering programs.

## Non-goals for the current milestone

- Claiming general Windows application compatibility.
- Claiming NTFS, registry, GUI, networking, audio, or broad USB support without end-to-end evidence.
- Treating source-file presence, compilation, or a single hello-world executable as proof of subsystem completeness.

## Status and evidence

See [active task checklists](in-progress/README.md) and [internal audits](audit/README.md). Task completion requires the acceptance criteria and evidence described in each task.
