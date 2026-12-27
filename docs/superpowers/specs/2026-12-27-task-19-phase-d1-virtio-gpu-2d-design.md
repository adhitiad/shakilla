# TASK-19 Phase D1 — virtio-gpu 2D command path (Design)

**Date:** 2026-12-27
**Scope:** D1 only (real virtio-gpu 2D in QEMU, no virgl/3D accel)

## Goal
Prove a real virtio-gpu 2D command path on QEMU: create 2D resource, attach backing, set scanout, transfer, flush. Deterministic self-test marker.

## Non-goals
- No virgl/3D/accel claim.
- No full compositor integration with virtio-gpu scanout (software path remains). 
- No new window manager.

## Approach
- Extend `kernel/src/drivers/virtio/gpu.rs` (split into module dir if >500 lines) with small controlq command helpers.
- Commands: RESOURCE_CREATE_2D (format B8G8R8A8_UNORM), ATTACH_BACKING (single DMA entry), SET_SCANOUT, TRANSFER_TO_HOST_2D, RESOURCE_FLUSH.
- Backing buffer: DmaBuffer sized for 64x64x4; fill deterministic pattern.
- Verify RESP_OK_NODATA (0x1100) for mutating commands and RESP_OK_DISPLAY_INFO for info.
- Emit `VIRTIO_GPU_2D_OK` / `VIRTIO_GPU_2D_FAIL <reason>`.

## Verification
lint, kernel check 0 warning/error, xtask test.
