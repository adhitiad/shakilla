# TASK-19 Phase D0 GPU Contract + Validation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a bounded, validated GPU command/resource/fence contract (software-only, no virtio-gpu hardware) for TASK-19 Phase D preparation.

**Architecture:** Fixed-capacity resource table and fence queue with explicit validation errors. No heap in hot path. Mock backend in self-test proves validation, fence completion, and device-loss fallback. No acceleration claim.

**Tech Stack:** Rust `no_std` kernel, display modules, QEMU xtask markers.

**Spec:** `docs/superpowers/specs/2026-12-26-task-19-phase-d0-gpu-contract-design.md`

## Global Constraints

- No hand-written source file > 500 lines.
- No `unwrap()`/`expect()` in kernel/compatibility code.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` must pass with 0 warnings and 0 errors.
- `cargo run -p xtask -- test` must pass (QEMU exit 33 + required markers). Do not claim it works without running it.
- No silent out-of-bounds writes; invalid input returns explicit errors.
- Bounded memory; no heap allocation in validation/submit path.

---

### Task 1: GPU contract module

**Files:**
- Create: `kernel/src/drivers/display/gpu_contract.rs`
- Modify: `kernel/src/drivers/display/mod.rs`

- [ ] **Step 1: Define IDs/errors/resource table/fence queue/command validation**
- [ ] **Step 2: Compile check**
- [ ] **Step 3: Commit**

### Task 2: Self-test + QEMU marker

**Files:**
- Modify/Create: `kernel/src/drivers/display/gpu_contract.rs` (selftest) or separate test module
- Modify: `kernel/src/drivers/display/mod.rs`
- Modify: `xtask/src/qemu/mod.rs`

- [ ] **Step 1: Add deterministic mock self-test (valid create/submit/fence, invalid handle/offset/size, device-lost fallback)**
- [ ] **Step 2: Wire marker `GRAPHICS_GPU_CONTRACT_OK/FAIL`**
- [ ] **Step 3: Compile/check and commit**

### Task 3: Docs/checklist and full verification

**Files:**
- Modify: `docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md`
- Modify: `docs/internal/subsystems/drivers.md`

- [ ] **Step 1: Update docs/checklist honestly (D0 prep only, no virtio-gpu accel claim)**
- [ ] **Step 2: Run lint/check/xtask test**
- [ ] **Step 3: Commit**
