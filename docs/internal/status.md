# Project Status and Evidence

- Last reviewed: 2026-12-26 (doc status sync for TASK-13/16/17; code evidence references unchanged from `290552c`)
- Next review due: at the next release tag, or 2027-03-24, whichever comes first
- Purpose: one auditable place for what each subsystem has actually been
  verified to do, with the evidence that proves it.

This page is the subsystem-level status source. It sits between two finer
sources: [api-reference.md](../public/api-reference.md) (per-API rows) and the
[Application Compatibility Workload Register](application-compatibility-workloads.md)
(third-party programs). A status here is never inferred from source-code
presence.

## Status vocabulary

| Status | Meaning | Evidence requirement |
| --- | --- | --- |
| **Tested** | The documented scope is exercised by the automated suite (success and, where applicable, failure paths) on both firmwares or the stated harness. | Named serial marker, CI job, or reproducible command. |
| **Partial** | Works, but a material part of the scope is unexercised, deviates, or is hardware-limited. | Same as Tested for the covered part; the gap and its owning task are named. |
| **Implemented** | Code exists but the automated suite does not exercise it. | None possible yet; the row states what coverage would require. |
| **Stub** | The code exists for shape but performs no real work. | None. |
| **Unsupported** | Not implemented; the loader or API rejects it. | Rejection path or roadmap entry. |
| **Planned** | Roadmap item only. | Roadmap entry. |
| **Failing** | A test that should pass currently fails, or a documented defect blocks the claimed behavior. | The failing run or defect ID. |

The API matrix uses the same vocabulary for individual exports; the workload
register uses evidence stages (`Inspected` → `Loaded` → `Executed` →
`Conformance-tested`). A subsystem status does not upgrade any API row or
workload stage.

## Evidence sources

| Source | Location | What it proves |
| --- | --- | --- |
| Required serial markers (30) | `xtask/src/qemu/mod.rs` `REQUIRED_MARKERS` | The guest reached and completed the documented workload; failure markers reject a run. |
| Conformance checks | `userland/samples/conformance*.c` (106 distinct named checks) | Per-API success and rejection paths; `CONFORM_ALL_OK` only prints when all pass. |
| Boot test | `cargo run -p xtask -- test [--firmware uefi] [--release]` | Both firmwares, QEMU isa-debug-exit code 33. |
| CI | GitHub Actions `CI` workflow | The same boot test plus lint, Clippy and license audit on the pushed commit. |
| Release | GitHub Actions `Release` workflow, tag `v*` | Tested release images, `MANIFEST.txt` provenance, verified `SHA256SUMS`, published bundle. |
| Parser tests | `cargo test -p shakilla-pe` | Host-side PE parser fixtures independent of boot. |

Latest green evidence: CI run
[51271255337](https://github.com/adhitiad/shakilla/actions/runs/51271255337) at
`b7d226d`; release run
[51267504611](https://github.com/adhitiad/shakilla/actions/runs/51267504611) at
tag `v0.0.1-alpha` (`f844fbe`).

## Subsystem status

| Subsystem | Status | Verified | Gap and owning task | Last verified |
| --- | --- | --- | --- | --- |
| Boot and firmware (BIOS, UEFI) | Tested | Boots and exits 33 under both firmwares; PE relocation evidence in CI | QEMU only, no physical hardware | `b7d226d`, 2026-12-23 |
| Kernel core (arch, interrupts, serial, init) | Tested | `KERNEL_OK`; GDT/IDT/PIC/PIT/syscall MSRs/SSE initialization | Single CPU only | `b7d226d`, 2026-12-23 |
| Memory management | Tested | `MEM_SELFTEST_OK`, `MEM_STRESS_OK`, `VM_REGION_OK`, `DEMAND_ZERO_OK`; allocator/paging/teardown invariants, demand-zero paging, per-process accounting, W^X enforced | Demand paging implemented (zero-fault only), TLB shootdown contract defined (TASK-13), no swap/COW/huge pages; VRAM discovery gated on TASK-15 | `6b131aa`, 2026-12-24 |
| Scheduler and threads | Partial | `THREAD_OK`, `THREAD_WAIT_OK`, `WAIT_MULTI_OK`, `RESUME_THREAD_OK`, `LIFECYCLE_OK`, `PREEMPT_OK`, `PRIORITY_OK`, `SMP_SCALE_OK`, `[smp] cpuN ipi ok`, per-CPU dispatch/preemption counters (TASK-13 evidence) | Timer preemption and SMP (`-smp 1/2/4` BIOS, `-smp 2` UEFI) verified per TASK-13; gaps remain: strict-priority baseline (no aging/boost), no affinity API, process ownership serializes a process to one CPU at a time, deviations D4a/D10/D11 still tracked; TASK-13 closed, follow-up work tracked by TASK-16/TASK-17 | `290552c` (doc sync 2026-12-26; see TASK-13 log refs) |
| Syscall boundary and NT API | Partial | `CONFORM_ALL_OK`; matrix has 50 Tested, 5 Partial, 8 Implemented rows | VEH, registry and directory syscalls are implemented but not exercised; caps (handles/TLS/processes) are not stress-tested; TASK-05/TASK-25 | `b7d226d`, 2026-12-23 |
| Performance measurement (clock, telemetry, trace, benchmark) | Partial | `CLOCK_OK`, `CLOCK_FALLBACK_OK`, `TELEMETRY_OK`, `TRACE_OK`, `BENCH_SELFTEST_OK`, `META_OK`, `BENCH_FRAMEWORK_OK`; 17 benchmark results in JSON with full environment metadata (TASK-17 A-D) | Phases A-D verified; E/F partially closed (CI `verify-bench` correctness gate wired, baseline report with unsupported=unavailable + overhead note). Fresh commit-linked BIOS/UEFI evidence refresh still needed for final closure. No physical hardware baseline; QEMU timing noise documented | `744636a` (A-D), doc sync 2026-12-26 |
| CPU features / SIMD / multicore evidence | Partial | `CPU_INFO_OK`, `FASTMEM_OK`, `BENCH_SELFTEST_OK`, `FPU_OK`, `SMP_SCALE_OK` (TASK-16 A-F, QEMU `qemu64`/`-cpu max`, `--smp 1/2`) | Phases A-F done in QEMU; open QEMU-verifiable evidence gated on TASK-17 (sub-ms latency/context-switch). Cache-locality/false-sharing/bandwidth measurement **blocked on physical hardware** (QEMU TCG has no cache model) — not active backlog. Intra-process SMP scaling limited by TASK-13 process-ownership model; no physical CPU evidence | doc sync 2026-12-26 (see TASK-16) |
| PE loader | Tested | `HELLO_PE_OK`, `TLS_CALLBACK_OK`, `CHILD_OK`; 22 parser tests; W^X enforced | PE32+ only; forwarded exports, delay/bound imports, API sets, load config and .NET rejected; TASK-04 | `b7d226d`, 2026-12-23 |
| Windows process environment (TEB/PEB, handles, process lifecycle) | Tested | `LIFECYCLE_OK`, `CHILD_OK`; K1/K2/K3 fixed, D1-D11 documented | No SEH/unwind, no object reference counting, incomplete PEB/FPU context; TASK-06/TASK-25 | `b7d226d`, 2026-12-23 |
| Filesystem and storage | Partial | `FS_READ_OK`, `FS_PERSIST_OK`, `FS_DISK_FULL_OK`, `FS_IO_ERROR_OK` | Initramfs read-only; writable storage is per-process in-memory plus an optional FAT12 volume whose image is not created by the build; provisional ATA PIO; no directory create/remove/rename, ACLs, journaling or page cache; TASK-28/TASK-15/TASK-18 | `b7d226d`, 2026-12-23 |
| Input | Partial | `STDIN_OK` deterministic COM2 injection (TASK-08); USB HID keyboard enumerated under QEMU emulation | PS/2 keyboard IRQ delivery unverified; no physical keyboard/mouse validation | `b7d226d`, 2026-12-23 |
| USB stack | Partial | `USB_DESCRIPTOR_SELFTEST_OK`, `USB_ENUMERATION_OK`, `UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK`, `UVC_MJPEG_OK` (TASK-09) | UHCI only; QEMU-emulated devices only; UVC stream is synthetic; no mass storage or other device classes; TASK-15 | `b7d226d`, 2026-12-23 |
| Userland DLLs (`ntdll`, `kernel32`) | Partial | API matrix: 50 Tested, 5 Partial, 8 Implemented exports | No `kernelbase`, no full Win32 surface; implemented-but-unexercised exports need tests; TASK-25 | `b7d226d`, 2026-12-23 |
| Release and CI | Tested | Tag `v0.0.1-alpha` published from a green run with manifest and verified checksums; CI green on `main` | No bit-for-bit reproducibility; Clippy warnings not yet denied; see [reproducibility.md](reproducibility.md) | `f844fbe` (tag), 2026-12-23 |

No subsystem is currently classified **Failing**: the latest CI and release runs
are green and the known defects are documented deviations (D1-D11) or limits
above.

## Review cadence

A status row is **stale** - and must be re-verified before it is cited - when any
of these is true:

1. A release tag is created: the tag run re-verifies the whole boot workload, so
   every row is refreshed then.
2. A merged change touches the subsystem's source, its API rows, or its limits.
3. The row is older than 90 days.
4. The toolchain channel, QEMU or OVMF changed materially (they are not pinned).

Next review due: at the next release tag or 2027-03-23, whichever comes first.
When reviewing, update the commit, date, statuses and the header of this page;
never delete a gap to make the table look healthier.
