# TASK-18 — Storage I/O Optimization

- Priority: P1
- Status: In progress — Phase 2: block_io contract + virtio-blk async path benchmarked (QEMU BIOS/UEFI)
- Evidence: `kernel/src/block_io/` (request/queue/self-test), `kernel/src/drivers/virtio/blk/{mod,async_io}.rs`, `kernel/src/bench/storage/`, `xtask/src/qemu/mod.rs` (`BLOCK_IO_OK`, `STORAGE_BENCHMARK_OK`), `docs/public/reports/2026-12-26-TASK-18-storage-io-report.md`
- Depends on: TASK-07, TASK-15, TASK-17

## Objective

Build a scalable and safe storage I/O path on top of a defined writable-storage contract and validated block-device drivers. Improve throughput and tail latency for the workloads and devices Shakilla actually supports.

## Current baseline and gap

TASK-07 defines the VFS and persistent writable-storage foundation. TASK-15 owns device discovery, driver lifecycle and initial block-device drivers. The current architecture documents initramfs-backed read-only file access and an in-memory writable filesystem used by the UVC frame consumer; it does not establish a persistent, general-purpose block I/O stack with measurable queueing, caching, flush and error semantics.

## Progress

### 2026-12-25 — Block I/O contract foundation

Implemented `kernel/src/block_io/mod.rs`:

- `BlockRequest` structure with ID, LBA, sectors, operation type, data buffer
- `BlockOp` enum (Read, Write, Flush) and `BlockStatus` completion states
- `BlockQueue` with bounded depth, enqueue/dequeue, statistics tracking
- Timeout constants (100 Hz = 10 ms per tick)
- Request ID allocation for tracing and cancellation
- `BlockDeviceOps` trait for driver implementation

### 2026-12-26 — Async virtio-blk path + deterministic self-test + benchmark evidence

- `kernel/src/block_io/` split/refined: request context (`with_context`), queue lifecycle/timeout/cancel/reset behavior, and deterministic mock self-test (`kernel/src/block_io/selftest/`) emitting `BLOCK_IO_OK`.
- `kernel/src/drivers/virtio/{queue.rs,blk/mod.rs,blk/async_io.rs}`: fixed 3-descriptor async slots with per-slot DMA buffers, non-blocking submit/poll, completion accounting, reset, and a `BlockDeviceOps` adapter; sync path remains.
- `kernel/src/bench/storage/` runs real virtio-blk sequential/random read/write workloads (32 ops/run, 4 warmup, 16-sector region, depths 1/4/16 async vs sync) and emits `STORAGE_BENCHMARK_OK`.
- `xtask` requires `BLOCK_IO_OK` and `STORAGE_BENCHMARK_OK`; rejects `BLOCK_IO_FAIL`/`STORAGE_BENCHMARK_FAIL`.
- Verification (observed): `cargo check -p shakilla-kernel --target x86_64-unknown-none` (0 warnings, 0 errors), `cargo run -p xtask -- lint` (238 files OK), BIOS `cargo run -p xtask -- test` exit 33, UEFI `cargo run -p xtask -- test --firmware uefi` exit 33. Evidence/report: `docs/public/reports/2026-12-26-TASK-18-storage-io-report.md`.

### 2026-12-26 — Flush path (minimal, virtio-blk)

- Added virtio-blk flush support (`VIRTIO_BLK_T_FLUSH`) when `VIRTIO_BLK_F_FLUSH` is negotiated (sync + async slot path). Boot self-test issues flush when supported. `block_io` mock self-test already covers flush accept/reject contract.
- Added limited reboot-persistence evidence: xtask runs a second QEMU boot on the same `disk.img` and requires `FS_REBOOT_PERSIST_OK` (sentinel written by `conformance_fs.c`, verified after reboot). This is not power-loss/crash durability, not end-to-end filesystem flush, and not a full durability proof.
- Not implemented: write-back cache/read-ahead, filesystem durability guarantees, power-loss/failure-injection durability proof, or cache invalidation policy. Flush support alone is not a durability claim.

### 2026-12-26 — Read-ahead sequential (small, virtio-blk sync reads)

- Added bounded 8-sector read cache + 4-sector sequential prefetch for virtio-blk sync reads (`kernel/src/drivers/virtio/blk/read_ahead.rs`). Writes invalidate cached LBA; async write submit invalidates; async read completion can populate cache; reset clears cache.
- Added metrics (`hits/misses/prefetch_issued/prefetch_used/prefetch_wasted`) and A/B benchmark mode (`sync-ra-off` vs `sync-ra-on`) for sequential/random reads.
- BIOS A/B (QEMU TCG, single run): sequential_read 6202 IOPS off -> 6563 on (hits=24 misses=8 prefetch 24/24/0); random_read 6706 off -> 6739 on (hits=0 misses=32).
- UEFI A/B (QEMU TCG, single run): sequential_read 5647 IOPS off -> 5948 on (hits=24 misses=8 prefetch 24/24/0); random_read 6904 off -> 6113 on (hits=0 misses=32, noisy/regression signal).
- Not implemented: write-back, filesystem/volume flush integration, durable write-back policy, multi-run/stable-host baseline. Single-run QEMU TCG numbers are noisy and not a regression-grade claim.

## Scope

### Block I/O contract
- Define request lifecycle, operation types, ordering, completion, cancellation, timeout, retry policy and error propagation.
- Define buffer ownership, alignment, maximum transfer size, scatter/gather limits and DMA mapping/coherency rules with TASK-15.
- Separate filesystem/VFS semantics (TASK-07) from block-device scheduling and transport.
- Preserve durability semantics: distinguish write completion from durable media completion; support flush/barrier semantics where the device advertises them.
- Define device removal/reset behavior and prevent use-after-free of in-flight requests.

### Queueing and concurrency
- Add bounded request queues and asynchronous submission/completion.
- Introduce multiple hardware/software queues only when the selected device supports them; retain a correct single-queue fallback.
- Batch or merge adjacent requests when it reduces overhead without violating ordering or latency constraints.
- Avoid head-of-line blocking between unrelated devices and workloads.
- Keep device queue scheduling distinct from CPU thread scheduling in TASK-13.

### Caching and read-ahead
- Define a page/block cache with explicit ownership, coherency, invalidation and memory-pressure behavior coordinated with TASK-14.
- Add read-ahead only for detected or explicitly declared sequential patterns; measure its impact on random workloads.
- Add write-back only with bounded dirty-page accounting, flush policy, crash-consistency design and correct sync semantics. Do not claim durability without reboot/failure tests.
- Avoid duplicate caching layers unless their responsibilities and invalidation rules are documented.
- Keep HDD-oriented request ordering separate from SSD/NVMe multi-queue tuning.
- For multi-storage configurations (default: one M.2 NVMe and one M.2 SATA/AHCI), maintain separate request queues per storage device; do not merge requests from different controllers unless their drivers explicitly support cross-device merge with correct completion tracking and ordering. Per-device queue depth limits, timeout and cancellation are applied independently.
- NVMe SSD queues are identified by queue identifier (QID) in the submission queue; SATA/AHCI queues use command list ordering. Do not conflate the two queue models.
- Support boot-device selection after TASK-15 enumerates storage devices: the block-device subsystem should route I/O to the selected boot device without impacting other detected storage controllers.

### Validation and performance
- Start with a deterministic QEMU device (for example virtio-blk) after TASK-15 provides a tested driver.
- Add workload tests for sequential/random reads and writes, mixed I/O, queue depth, concurrency, flush, error, timeout and reset.
- Measure throughput, IOPS, average and tail latency, CPU cost, queue wait and cache hit/miss rates using TASK-17.
- Test data integrity across repeated writes, unclean shutdown/failure injection where practical, and reboot persistence through TASK-07's filesystem.

## Checklist

- [x] Document block request structures, lifecycle, ordering and error contract.
- [ ] Define DMA/buffer ownership, alignment, limits and cache-coherency requirements (virtio-blk async slot DMA ownership is implemented; cross-device contract still incomplete).
- [ ] Implement a bounded asynchronous request/complete path with a safe synchronous fallback (virtio-blk path implemented; FAT/AtaPio still synchronous).
- [ ] Add queue-depth limits, timeout, cancellation, reset and device-removal handling. (queue-depth limit, timeout, cancel, reset implemented; device-removal handling not implemented)
- [ ] Add multi-queue dispatch only for hardware that reports and passes validation for it.
- [ ] Define cache ownership and invalidation with TASK-14 and VFS integration with TASK-07.
- [ ] Add measured read-ahead and write-back policies with explicit durability/flush behavior.
- [ ] Add QEMU virtio-blk functional and failure-path tests; record the exact device model. (QEMU virtio-blk-pci functional/benchmark runs recorded; real device fault injection still missing)
- [ ] Add sequential, random and mixed-workload benchmarks through TASK-17. (sequential/random read/write done; mixed workload pending)
- [ ] Verify read/write integrity, filesystem persistence, flush semantics and memory-pressure behavior. (benchmark/self-test integrity checks pass; persistence/flush/memory-pressure pending)
- [ ] Update the device and storage support matrices only after end-to-end tests pass.

## Acceptance criteria

- The block I/O contract has tested request completion, ordering, timeout, cancellation and error semantics.
- A selected QEMU block device can execute repeatable read/write workloads with integrity and persistence evidence.
- Queue depth and multi-queue behavior are bounded by detected device capabilities and have a tested single-queue fallback.
- Cache/read-ahead/write-back changes demonstrate measured benefit on named workloads without data corruption or unbounded memory growth.
- Flush and durable-write claims are backed by tests; unsupported device guarantees remain explicit.

## Out of scope

- Claiming NTFS support or broad filesystem compatibility; TASK-07 owns the filesystem contract.
- Claiming every SATA, NVMe, USB-storage or RAID device is supported.
- Assuming more queues always improve performance.
- Reimplementing CPU scheduler/load balancing owned by TASK-13.
