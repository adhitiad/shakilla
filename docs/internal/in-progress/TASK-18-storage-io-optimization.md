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

#### Cross-device storage DMA/buffer contract (2026-12-26)

| Device | Access path | DMA | Buffer/ownership | Alignment/limits (current code) | Cache/coherency | Status |
|---|---|---|---|---|---|---|
| ATA PIO (`drivers/block.rs::AtaPio`) | sync `BlockDevice` via PIO ports | No | CPU copies through data port; caller owns `buf` only during call. | 512-byte sector; LBA28 range checked; no scatter/gather. | No DMA buffer. Flush via ATA `FLUSH_CACHE` command when used. | Implemented sync fallback. |
| virtio-blk (`drivers/virtio/blk/*`) | sync `BlockDevice` + async `BlockDeviceOps` adapter | Yes (legacy virtio queue) | Driver owns DMA descriptors/status/bounce buffers (`DmaBuffer`); caller owns request data until queue completion/reset success. Per-slot DMA reuse only after completion/reset. | 512-byte sector; queue depth bounded (`MAX_QUEUE_DEPTH=16`, virtio async slots 3); request max `MAX_SECTORS_PER_REQUEST=128`; DMA limited by device DMA limit when present. | x86_64 DMA treated cache-coherent for this transport; no explicit cache flush/invalidate in driver. Flush only when `VIRTIO_BLK_F_FLUSH`. | Implemented/tested QEMU. |
| AHCI (`drivers/ahci/*`) | controller/benchmark path | Yes | Controller owns command list/FIS/PRDT/data DMA allocations; caller buffer copied to/from DMA buffer per I/O. | 512-byte sector; single-sector read/write paths; PRDT entries bounded by controller setup. | x86_64 DMA treated cache-coherent; no non-coherent bounce/cache maintenance. | Driver exists; not wired to async block_io queue. |
| NVMe (`drivers/nvme/*`) | controller/benchmark path | Yes | Controller owns SQ/CQ/PRP DMA memory; caller buffer copied to/from DMA buffer per I/O. | 512-byte sector; queue entries sized by controller; single-sector transfer paths in current benchmark/controller code. | x86_64 DMA treated cache-coherent; no explicit non-coherent maintenance. | Driver exists; not wired to async block_io queue. |

Rules (all devices):
- One in-flight request buffer is bound to one device/queue; no cross-device buffer sharing or cross-device merge/reorder.
- Caller must not free/reuse request data after `submit` accepted until terminal completion; on reset failure buffer remains unsafe (DMA may still touch it).
- Driver-owned DMA memory may be reused only after completion or successful quiesce/reset proven by device.
- `SECTOR_SIZE=512`, `MAX_SECTORS_PER_REQUEST=128`, `MAX_QUEUE_DEPTH=16` are block_io contract limits; device-specific limits may be stricter.
- Non-coherent DMA devices are unsupported until explicit cache maintenance is added; current x86_64 QEMU/target paths assume coherent DMA. Real multi-device co-existence validation: **not done**.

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
- [x] Define DMA/buffer ownership, alignment, limits and cache-coherency requirements.
  - [x] virtio-blk: async-slot DMA ownership implemented. (evidence: `kernel/src/drivers/virtio/blk/async_io.rs`; marker `VIRTIO_BLK_OK` write/read-back; TASK-18 note 2026-12-26; report `docs/public/reports/2026-12-26-TASK-18-storage-io-report.md`; BIOS+UEFI QEMU exit 33)
  - [x] Cross-device contract (alignment/limits/cache-coherency) for all storage devices. (evidence: contract doc added below "Cross-device storage DMA/buffer contract (2026-12-26)"; code refs `kernel/src/block_io/mod.rs`, `kernel/src/drivers/block.rs`, `kernel/src/drivers/virtio/{queue.rs,blk/async_io.rs}`, `kernel/src/drivers/ahci/controller.rs`, `kernel/src/drivers/nvme/{queue.rs,controller.rs}`)
- [x] Implement a bounded asynchronous request/complete path with a safe synchronous fallback.
  - [x] virtio-blk: bounded async request/complete path implemented. (evidence: `kernel/src/drivers/virtio/{queue.rs,blk/mod.rs,blk/async_io.rs}`; markers `VIRTIO_BLK_OK`, `STORAGE_BENCHMARK_OK`; bench `kernel/src/bench/storage/`; commit `6391c9e`; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [x] FAT/AtaPio: synchronous-fallback decision (documented). (decision 2026-12-26: keep sync `BlockDevice` path for FAT/volume mount in `fs/volume.rs` and for ATA PIO; ATA PIO is polled/no-DMA so async queue would add complexity without real overlap. virtio-blk keeps async `BlockDeviceOps` adapter for block_io/bench. Revisit only when VFS/block_io integration + DMA/flush/cache contract is defined; evidence: `kernel/src/drivers/block.rs` `BlockDevice`/`AtaPio`, `kernel/src/block_io/mod.rs` `BlockDeviceOps`, `kernel/src/fs/volume.rs` sync mount path.)
- [ ] Add queue-depth limits, timeout, cancellation, reset and device-removal handling.
  - [x] Queue-depth limit. (evidence: `kernel/src/block_io/queue.rs` + `selftest/mod.rs`; marker `BLOCK_IO_OK`; commit `b599e55`; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [x] Timeout. (evidence: `kernel/src/block_io/{mod,queue}.rs` + `selftest/mod.rs`; marker `BLOCK_IO_OK`; commit `b599e55`; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [x] Cancel. (evidence: `kernel/src/block_io/{mod,queue}.rs` + `selftest/mod.rs`; marker `BLOCK_IO_OK`; commit `b599e55`; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [x] Reset. (evidence: `kernel/src/block_io/{mod,queue}.rs` + `selftest/mod.rs`; marker `BLOCK_IO_OK`; commit `b599e55`; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [ ] Device-removal handling.
- [ ] Add multi-queue dispatch only for hardware that reports and passes validation for it.
  - [ ] Capability detection + validation gate (only when device reports multi-queue).
  - [ ] Multi-queue dispatch implementation.
  - [ ] Single-queue fallback evidence on unsupported devices.
- [ ] Define cache ownership and invalidation with TASK-14 and VFS integration with TASK-07.
  - [x] virtio-blk sync read cache ownership/invalidation (bounded 8-sector cache, 4-sector prefetch; write/invalidate/reset rules). (evidence: `kernel/src/drivers/virtio/blk/read_ahead.rs`; A/B metrics in TASK-18 note 2026-12-26; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [ ] Define formal cache ownership/invalidation contract with TASK-14 (VM/page-cache boundary).
  - [ ] VFS integration with TASK-07 (shared cache policy across FS/block layer).
- [ ] Add measured read-ahead and write-back policies with explicit durability/flush behavior.
  - [x] Measured read-ahead (sequential) with A/B benchmark. (evidence: `kernel/src/drivers/virtio/blk/read_ahead.rs`; `STORAGE_BENCHMARK_OK`; BIOS 6202->6563 IOPS, UEFI 5647->5948 IOPS sequential; TASK-18 note 2026-12-26; report `docs/public/reports/2026-12-26-TASK-18-storage-io-report.md`)
  - [ ] Write-back policy with explicit durability/flush behavior.
  - [ ] End-to-end durability/flush semantics proven (filesystem + power-loss/failure-injection), not just virtio-blk flush.
- [ ] Add QEMU virtio-blk functional and failure-path tests; record the exact device model.
  - [x] QEMU virtio-blk-pci functional + benchmark runs recorded (device model: QEMU `virtio-blk-pci`). (evidence: `xtask/src/qemu/mod.rs` requires `BLOCK_IO_OK`/`STORAGE_BENCHMARK_OK`; `kernel/src/drivers/virtio/blk/mod.rs` emits `VIRTIO_BLK_OK`; TASK-18 note 2026-12-26; BIOS+UEFI QEMU exit 33)
  - [ ] Failure-path tests / real device fault injection.
- [x] Add sequential, random and mixed-workload benchmarks through TASK-17.
  - [x] Sequential/random read+write benchmarks. (evidence: `kernel/src/bench/storage/`; marker `STORAGE_BENCHMARK_OK`; commit `6391c9e`; report `docs/public/reports/2026-12-26-TASK-18-storage-io-report.md`; BIOS+UEFI QEMU exit 33 2026-12-26)
  - [x] Mixed read+write workload benchmark (`Workload::MixedReadWrite`, sync+async depths). (evidence: `kernel/src/bench/storage/workload.rs` + `mod.rs` runs all `WORKLOADS`; marker `STORAGE_BENCHMARK_OK` required by `xtask/src/qemu/mod.rs`; BIOS+UEFI QEMU exit 33 2026-12-26)
- [ ] Verify read/write integrity, filesystem persistence, flush semantics and memory-pressure behavior.
  - [x] Read/write integrity (benchmark/self-test checks). (evidence: `VIRTIO_BLK_OK` write/read-back; `BLOCK_IO_OK`; `STORAGE_BENCHMARK_OK`; TASK-18 note 2026-12-26)
  - [ ] Filesystem persistence / durable flush semantics end-to-end (beyond limited `FS_REBOOT_PERSIST_OK` reboot check).
  - [ ] Memory-pressure behavior.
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
