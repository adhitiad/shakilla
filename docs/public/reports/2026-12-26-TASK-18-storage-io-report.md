# TASK-18: Storage I/O Contract and Virtio-blk Benchmark Report

**Generated**: 2026-12-26  
**Commit**: 0f7d5d6  
**Profile**: debug  
**Toolchain**: x86_64-unknown-none  
**Build timestamp (from git commit metadata)**: 2026-12-25T19:16:48+07:00

This report supersedes the TASK-17 baseline's storage status note ("Storage benchmarks: Block request API not yet stable") for the implemented virtio-blk path only. The frozen TASK-17 baseline report remains unchanged at `docs/public/reports/baseline/TASK-17-baseline-report.md`.

## Environment

| Field | Value |
| --- | --- |
| Run date (host) | 2026-12-26 (Asia/Jakarta, +07:00) |
| QEMU | QEMU emulator version 10.2.1 (Debian 1:10.2.1+ds-1ubuntu3.4), WSL Ubuntu path |
| Firmware | BIOS and UEFI (OVMF) verified separately |
| QEMU machine | `-machine pc -m 256M -smp 1 -display none -no-reboot` |
| Storage device | QEMU `virtio-blk-pci` legacy transitional device (`1AF4:1001`), scratch raw disk `2048` sectors (1 MiB) |
| CPU (guest) | AuthenticAMD family 15 model 107 stepping 1, 1 logical CPU |
| Build profile | debug (`-O0 -g` defaults) |
| Benchmark framework | TASK-17 clock/bench markers + TASK-18 storage workload runner |

## Clock Metadata

### BIOS
- active: `source=tsc fallback=false resolution_ns=1 sub_tick=true coherence_error_ppm=588 frequency_hz=4195965373 accuracy_ppm=15625 invariant_tsc=false calibration_ticks=64`
- forced fallback: `source=pit fallback=true resolution_ns=10000000 sub_tick=false coherence_error_ppm=0 frequency_hz=unavailable accuracy_ppm=unavailable invariant_tsc=unavailable calibration_ticks=unavailable`

### UEFI
- active: `source=tsc fallback=false resolution_ns=1 sub_tick=true coherence_error_ppm=1535 frequency_hz=4195466439 accuracy_ppm=15625 invariant_tsc=false calibration_ticks=64`
- forced fallback: same as BIOS

## What Was Implemented (TASK-18 scope delivered)

- Additive `kernel/src/block_io/` contract: request lifecycle/status/timeout fields, bounded queue, async submit/poll completion model, synchronous fallback path, cancel/reset hooks.
- Deterministic mock self-test (`BLOCK_IO_OK`) covering queue lifecycle, timeout, cancellation/reset-safe behavior.
- Real virtio-blk async path: per-slot DMA buffers and fixed 3-descriptor chains, non-blocking submit/poll, completion accounting, reset support; synchronous path kept.
- Storage benchmark workload on virtio-blk (`STORAGE_BENCHMARK_OK`) comparing sync vs async queue depths for sequential/random read/write.

Not implemented/claimed: block cache, read-ahead, write-back, flush/durability semantics, FAT/volume integration, multi-queue hardware dispatch, AHCI/NVMe async queueing, persistence reboot tests beyond existing storage markers, or physical-disk performance claims.

## Methodology

- Device: virtio-blk, `sectors=2048`, benchmark region `lba=2032 sectors=16` (16-sector scratch region at end of disk).
- Workloads: `sequential_read`, `sequential_write`, `random_read`, `random_write`.
- Request size: 1 sector (512 bytes) per operation.
- Runs: 4 warmup operations, then 32 timed operations per run.
- Modes: `sync depth=1`, `async depth=1`, `async depth=4`, `async depth=16` (max async slots 16).
- Latency: submit-to-completion as reported by benchmark (includes queueing for async runs).
- Correctness gate: every run completed with `ok=32 errors=0`; benchmark failure marker is `STORAGE_BENCHMARK_FAIL`.
- No flush command is used (`supports_flush=false` in this path). No persistence claim is made from these runs.

## Results

### BIOS (QEMU, virtio-blk)

| Mode | Depth | Workload | Ops | OK | Err | Total ns | Avg lat ns | Min lat ns | Max lat ns | IOPS | KiB/s |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| sync | 1 | sequential_read | 32 | 32 | 0 | 4,963,829 | 91,304 | 82,450 | 119,745 | 6,446 | 3,223 |
| async | 1 | sequential_read | 32 | 32 | 0 | 6,474,190 | 133,975 | 82,109 | 1,204,447 | 4,942 | 2,471 |
| async | 4 | sequential_read | 32 | 32 | 0 | 4,100,959 | 299,959 | 162,400 | 363,470 | 7,803 | 3,901 |
| async | 16 | sequential_read | 32 | 32 | 0 | 3,736,520 | 966,169 | 893,838 | 1,044,843 | 8,564 | 4,282 |
| sync | 1 | sequential_write | 32 | 32 | 0 | 5,531,424 | 116,670 | 107,874 | 184,568 | 5,785 | 2,892 |
| async | 1 | sequential_write | 32 | 32 | 0 | 5,936,022 | 126,518 | 104,941 | 213,215 | 5,390 | 2,695 |
| async | 4 | sequential_write | 32 | 32 | 0 | 4,635,133 | 274,838 | 111,917 | 417,351 | 6,903 | 3,451 |
| async | 16 | sequential_write | 32 | 32 | 0 | 3,725,319 | 600,916 | 227,469 | 1,002,102 | 8,589 | 4,294 |
| sync | 1 | random_read | 32 | 32 | 0 | 4,661,778 | 89,217 | 75,442 | 100,066 | 6,864 | 3,432 |
| async | 1 | random_read | 32 | 32 | 0 | 5,065,616 | 100,787 | 95,862 | 126,441 | 6,317 | 3,158 |
| async | 4 | random_read | 32 | 32 | 0 | 4,064,004 | 297,773 | 228,250 | 338,255 | 7,874 | 3,937 |
| async | 16 | random_read | 32 | 32 | 0 | 3,623,451 | 940,787 | 870,016 | 1,034,374 | 8,831 | 4,415 |
| sync | 1 | random_write | 32 | 32 | 0 | 5,335,185 | 112,677 | 107,693 | 152,927 | 5,997 | 2,998 |
| async | 1 | random_write | 32 | 32 | 0 | 5,747,011 | 124,351 | 105,091 | 152,267 | 5,568 | 2,784 |
| async | 4 | random_write | 32 | 32 | 0 | 4,470,224 | 256,255 | 107,133 | 417,331 | 7,158 | 3,579 |
| async | 16 | random_write | 32 | 32 | 0 | 3,619,637 | 588,077 | 230,621 | 970,202 | 8,840 | 4,420 |

### UEFI (QEMU, virtio-blk)

| Mode | Depth | Workload | Ops | OK | Err | Total ns | Avg lat ns | Min lat ns | Max lat ns | IOPS | KiB/s |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| sync | 1 | sequential_read | 32 | 32 | 0 | 5,693,200 | 102,252 | 82,149 | 161,014 | 5,620 | 2,810 |
| async | 1 | sequential_read | 32 | 32 | 0 | 6,885,963 | 138,258 | 82,574 | 1,194,149 | 4,647 | 2,323 |
| async | 4 | sequential_read | 32 | 32 | 0 | 3,977,318 | 283,569 | 176,571 | 363,016 | 8,045 | 4,022 |
| async | 16 | sequential_read | 32 | 32 | 0 | 3,643,339 | 965,073 | 832,715 | 1,101,435 | 8,783 | 4,391 |
| sync | 1 | sequential_write | 32 | 32 | 0 | 5,857,743 | 118,499 | 105,149 | 171,319 | 5,462 | 2,731 |
| async | 1 | sequential_write | 32 | 32 | 0 | 7,327,806 | 152,158 | 119,615 | 365,951 | 4,366 | 2,183 |
| async | 4 | sequential_write | 32 | 32 | 0 | 5,279,733 | 264,921 | 132,263 | 394,162 | 6,060 | 3,030 |
| async | 16 | sequential_write | 32 | 32 | 0 | 4,948,517 | 761,712 | 292,856 | 1,273,494 | 6,466 | 3,233 |
| sync | 1 | random_read | 32 | 32 | 0 | 6,656,205 | 131,218 | 92,434 | 226,034 | 4,807 | 2,403 |
| async | 1 | random_read | 32 | 32 | 0 | 6,749,685 | 128,913 | 100,609 | 202,214 | 4,740 | 2,370 |
| async | 4 | random_read | 32 | 32 | 0 | 5,483,609 | 376,024 | 272,665 | 553,137 | 5,835 | 2,917 |
| async | 16 | random_read | 32 | 32 | 0 | 4,300,402 | 1,113,345 | 903,235 | 1,548,318 | 7,441 | 3,720 |
| sync | 1 | random_write | 32 | 32 | 0 | 6,653,937 | 145,823 | 112,611 | 274,170 | 4,809 | 2,404 |
| async | 1 | random_write | 32 | 32 | 0 | 7,359,915 | 157,907 | 123,138 | 340,928 | 4,347 | 2,173 |
| async | 4 | random_write | 32 | 32 | 0 | 5,906,726 | 313,040 | 142,554 | 612,331 | 5,417 | 2,708 |
| async | 16 | random_write | 32 | 32 | 0 | 5,254,912 | 787,082 | 362,401 | 1,340,517 | 6,089 | 3,044 |

## Observations (bounded)

- Correctness: all reported runs completed with `ok=32 errors=0` on both BIOS and UEFI.
- Throughput: async depth 16 improved IOPS vs sync in every measured workload on both firmwares (BIOS +33% to +48%, UEFI +18% to +56% depending on workload). This is a single QEMU/TCG snapshot, not a statistical confidence claim.
- Latency: average/min/max latency generally rises with async depth because requests spend time queued/in flight; throughput gain comes from overlap, not lower per-request latency.
- Async depth 1 overhead: depth 1 async was slightly slower than sync in most runs (notably sequential reads/writes), showing submit/poll bookkeeping overhead when no real queueing benefit exists.
- UEFI vs BIOS: absolute numbers differ (UEFI lower in this capture for several workloads). Same machine model/QEMU build, but firmware path and timing noise differ; do not treat as a firmware regression conclusion.

## Limitations

- QEMU TCG timing noise is significant; single-run numbers are not regression-grade baselines.
- Only virtio-blk legacy transport was measured. AHCI/NVMe async queue paths were not benchmarked.
- Fixed workload shape: 512-byte single-sector requests, 16-sector working set, 32 ops/run, 4 warmup, max 16 slots.
- No flush/barrier measurement, no write-back cache, no read-ahead, no filesystem-level workload, no mixed concurrent device test.
- No persistence/power-loss test is included in this report; existing `FS_PERSIST_OK` covers the FAT volume path, not this benchmark harness.
- No physical hardware measurement.

## Evidence

- BIOS test (`cargo run -p xtask -- test`): exit code 33; includes `BLOCK_IO_OK`, `STORAGE_BENCHMARK_OK`, `VIRTIO_BLK_OK`, `USER_EXIT_OK`. Capture: `E:\opencode\tmp\task18-test.log`.
- UEFI test (`cargo run -p xtask -- test --firmware uefi`): exit code 33; includes `BLOCK_IO_OK`, `STORAGE_BENCHMARK_OK`, `VIRTIO_BLK_OK`, `USER_EXIT_OK`. Captures: `E:\opencode\tmp\task18-uefi.log`, `E:\opencode\tmp\task18-uefi-serial.log`.
- Required serial markers now include `BLOCK_IO_OK` and `STORAGE_BENCHMARK_OK` (`xtask/src/qemu/mod.rs`).
