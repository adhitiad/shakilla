# TASK-19 Phase D0 — GPU Contract + Validation Scaffold (Design)

**Date:** 2026-12-26
**Status:** Proposed (Phase D gated by TASK-15 virtio-gpu)
**Scope:** D0 only (software contract/validation, no real virtio-gpu hardware)

## Goal

Define and test the GPU-facing software contracts now (buffer/resource/command validation, fences/state, device-loss/fallback model) so TASK-15 virtio-gpu can plug in later without reshaping APIs.

## Non-goals

- No real virtio-gpu driver, no MMIO/IRQ/DMA.
- No GPU acceleration claim.
- No 3D.

## Approach

1. `kernel/src/drivers/display/gpu_contract.rs`
   - IDs/types: `ResourceId`, `FenceId`, `GpuBufferKind` (explicit).
   - `GpuError` (invalid handle/size/offset/op, device lost, unsupported, out of memory budget).
   - `ValidatedCommand`/`GpuCommand` small enum (CreateResource, ReleaseResource, Submit2D, Present) with bounds/size validation.
   - `GpuResourceTable` fixed-capacity table (bounded) tracking resource size/state.
   - `FenceQueue` fixed-capacity ring tracking submitted/completed fences.
2. Mock/software backend in self-test implementing the contract (no hardware) to prove validation + fence completion + device-loss fallback behavior.
3. Marker `GRAPHICS_GPU_CONTRACT_OK/FAIL`.
4. Docs: record as D0 prep, explicitly "not virtio-gpu acceleration".

## Verification
- lint, kernel check 0 warning/error, xtask test.
