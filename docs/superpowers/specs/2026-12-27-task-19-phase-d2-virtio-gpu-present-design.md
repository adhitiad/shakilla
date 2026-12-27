# TASK-19 Phase D2 — virtio-gpu 2D present integration (Design)

**Date:** 2026-12-27
**Scope:** D2 (virtio-gpu 2D scanout present path integrated with presenter; no virgl/3D accel)

## Goal
Route a composed software frame to virtio-gpu 2D scanout (transfer+flush) when available, with explicit fallback to boot framebuffer.

## Approach
- `virtio/gpu.rs`: keep a fixed scanout/backing (64x64, B8G8R8A8). Add `present_bytes(width,height,pitch,format,bytes)` (bounded, validates) that copies/converts into backing DMA buffer then TRANSFER_TO_HOST_2D + RESOURCE_FLUSH. Expose `try_present_composed(...)` locking INSTANCE.
- `display/presenter.rs`: add `try_present_virtio_gpu(layers)` composing into a scratch SurfaceBuffer matching virtio-gpu scanout size and calling virtio gpu present; returns Ok(false) when unavailable. Add `present_with_fallback(...)` (try virtio-gpu, then bootfb).
- Self-test: real QEMU virtio-gpu present path via mock layers -> VIRTIO_GPU_PRESENT_OK/FAIL marker. Also fallback test.
- No virgl/3D.

## Verification
lint, kernel check 0 warning/error, xtask test.
