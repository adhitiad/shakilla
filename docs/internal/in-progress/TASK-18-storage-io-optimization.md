# TASK-18 — Storage I/O Optimization

- Priority: P1
- Status: In progress — Phase 1: Block I/O contract defined
- Evidence: `kernel/src/block_io/mod.rs` (request structures, queue management)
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

Drivers (virtio-blk, AHCI, NVMe) expose `benchmark_sector_count`,
`benchmark_read`, `benchmark_write` functions that can be wrapped by this
contract. Next steps: async request submission, flush semantics, benchmarks.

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
- [ ] Define DMA/buffer ownership, alignment, limits and cache-coherency requirements.
- [ ] Implement a bounded asynchronous request/complete path with a safe synchronous fallback.
- [ ] Add queue-depth limits, timeout, cancellation, reset and device-removal handling.
- [ ] Add multi-queue dispatch only for hardware that reports and passes validation for it.
- [ ] Define cache ownership and invalidation with TASK-14 and VFS integration with TASK-07.
- [ ] Add measured read-ahead and write-back policies with explicit durability/flush behavior.
- [ ] Add QEMU virtio-blk functional and failure-path tests; record the exact device model.
- [ ] Add sequential, random and mixed-workload benchmarks through TASK-17.
- [ ] Verify read/write integrity, filesystem persistence, flush semantics and memory-pressure behavior.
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
