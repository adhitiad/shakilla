# TASK-19 Phase D2 virtio-gpu Present Integration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Integrate virtio-gpu 2D scanout into presenter with fallback and real QEMU marker.

**Architecture:** Reuse existing virtio-gpu controlq/2D commands. Keep fixed-size backing resource. Presenter composes into scratch buffer and submits to virtio-gpu; if unavailable falls back to boot framebuffer.

**Tech Stack:** Rust no_std kernel, virtio queue/DMA, display compositor/presenter, QEMU xtask markers.

## Global Constraints
- No hand-written source file > 500 lines.
- No `unwrap()`/`expect()` in kernel/compatibility code.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` must pass with 0 warnings and 0 errors.
- `cargo run -p xtask -- test` must pass (QEMU exit 33 + required markers). Do not claim it works without running it.
- No silent out-of-bounds writes; invalid input returns explicit errors.
- Bounded memory; no heap allocation in command/present path.

---
### Task 1: virtio-gpu present API + presenter integration
**Files:**
- Modify: `kernel/src/drivers/virtio/gpu.rs` (split if needed)
- Modify: `kernel/src/drivers/display/presenter.rs`
- Modify: `kernel/src/drivers/display/mod.rs` (export/wiring as needed)
- Modify: `xtask/src/qemu/mod.rs`

- [ ] Add fixed scanout present support in virtio-gpu (store backing DMA + dimensions/resource id). Add `pub fn try_present_frame(info: crate::drivers::display::contract::SurfaceInfo, bytes: &[u8]) -> Result<bool, crate::drivers::display::contract::DisplayError>` (or Result<bool, &'static str>) that returns Ok(false) when no device; copies/converts pixels into backing and issues TRANSFER_TO_HOST_2D + RESOURCE_FLUSH.
- [ ] Add presenter function to compose into fixed-size scratch buffer and call virtio-gpu present; add fallback `present_with_fallback` (virtio-gpu then bootfb).
- [ ] Add self-test in presenter/display path: when virtio-gpu present available in QEMU, compose test frame and present -> print `VIRTIO_GPU_PRESENT_OK`; on failure `VIRTIO_GPU_PRESENT_FAIL <reason>`. Test must be real (no fake). If no virtio-gpu device, fail explicitly? (QEMU has it).
- [ ] Wire marker in xtask required/failure markers.
- [ ] Compile/check and run xtask test.
- [ ] Commit.

### Task 2: Docs/evidence
**Files:**
- Modify: `docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md`
- Modify: `docs/internal/subsystems/drivers.md`
- [ ] Record D2 evidence honestly (2D scanout present integration, fallback, no virgl/accel). Run verification. Commit.
