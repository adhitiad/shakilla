# TASK-19 Phase D1 virtio-gpu 2D Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a real virtio-gpu 2D command-path self-test (resource/backing/scanout/transfer/flush) on QEMU, no virgl/accel.

**Architecture:** Reuse existing virtio transport/queue/DMA. Add small command structs/helpers in virtio gpu module; run deterministic 2D sequence during driver start/self-test and emit marker.

**Tech Stack:** Rust no_std kernel, virtio queue/DMA, QEMU xtask markers.

## Global Constraints
- No hand-written source file > 500 lines.
- No `unwrap()`/`expect()` in kernel/compatibility code.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` must pass with 0 warnings and 0 errors.
- `cargo run -p xtask -- test` must pass (QEMU exit 33 + required markers). Do not claim it works without running it.
- No silent out-of-bounds writes; invalid input returns explicit errors.
- Bounded memory; no heap allocation in command path.

---
### Task 1: 2D command helpers + self-test
**Files:**
- Modify/Create: `kernel/src/drivers/virtio/gpu.rs` (split into `kernel/src/drivers/virtio/gpu/` if needed)
- Modify: `xtask/src/qemu/mod.rs` (markers)

- [ ] Add repr(C) command/response structs for 2D commands (RESOURCE_CREATE_2D, RESOURCE_ATTACH_BACKING, SET_SCANOUT, TRANSFER_TO_HOST_2D, RESOURCE_FLUSH). Use B8G8R8A8_UNORM.
- [ ] Add helper to submit command on ctrlq and expect RESP_OK_NODATA.
- [ ] Run deterministic 64x64 pattern: create resource id 1, attach backing DMA buffer, set scanout 0, transfer, flush. On success print `VIRTIO_GPU_2D_OK`; on failure print `VIRTIO_GPU_2D_FAIL <reason>` and return DriverError (or keep VIRTIO_GPU_OK behavior clear).
- [ ] Add `VIRTIO_GPU_2D_OK` to expected markers and `VIRTIO_GPU_2D_FAIL` to failure markers.
- [ ] Compile/check and run xtask test.
- [ ] Commit.

### Task 2: Docs/evidence
**Files:**
- Modify: `docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md`
- Modify: `docs/internal/subsystems/drivers.md`

- [ ] Record D1 2D evidence honestly (no virgl/accel claim). Run verification. Commit.
