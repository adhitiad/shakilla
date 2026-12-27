# TASK-19 Phase C Present Path + Fallback Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an end-to-end software present path (compose -> display device -> present) with explicit fallback when no display is available.

**Architecture:** Reuse existing `compositor::compose` and `DisplayDevice` contract. Add a small `presenter` module that composes layers directly into a device surface and calls `present()`. A mock `DisplayDevice` in self-test proves the path without touching physical output.

**Tech Stack:** Rust `no_std` kernel, display contract/compositor/buffer, QEMU xtask markers.

**Spec:** `docs/superpowers/specs/2026-12-26-task-19-phase-c-present-design.md`

## Global Constraints

- No hand-written source file > 500 lines.
- No `unwrap()`/`expect()` in kernel/compatibility code.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` must pass with 0 warnings and 0 errors.
- `cargo run -p xtask -- test` must pass (QEMU exit 33 + required markers). Do not claim it works without running it.
- No silent out-of-bounds writes; invalid input returns explicit errors.
- Bounded memory; no heap allocation in present/compose path.

## Review Focus

- Present path must call `device.present()` only after successful compose.
- Fallback path must be explicit and safe when no boot framebuffer is active.
- Self-test must not corrupt physical display; use off-screen/mock device.
- Damage/result reflects composed frame.

---

### Task 1: Presenter module

**Files:**
- Create: `kernel/src/drivers/display/presenter.rs`
- Modify: `kernel/src/drivers/display/mod.rs`

**Interfaces:**
- Consumes: `DisplayDevice`, `Surface`/`SurfaceBuffer`, `Layer`, `compositor::compose`, `DisplayError`.
- Produces: `pub struct PresentResult { pub damage: DamageRect, pub presented: bool }`, `pub fn present_to_device<D: DisplayDevice>(device: &mut D, layers: &[Layer<'_>]) -> Result<PresentResult, DisplayError>`.

- [ ] **Step 1: Implement present_to_device**

Get mutable surface from device, compose layers into it, call `device.present()` on success, return damage + presented=true.

- [ ] **Step 2: Add fallback helper**

Add `pub fn try_present_boot_framebuffer(layers: &[Layer<'_>]) -> Result<bool, DisplayError>` that locks `bootfb::ACTIVE`; if none returns Ok(false); if some, presents and returns Ok(true). Keep lock scope minimal.

- [ ] **Step 3: Export module**

Add `pub mod presenter;` to `mod.rs`.

- [ ] **Step 4: Compile check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 5: Commit**

```bash
git add kernel/src/drivers/display/presenter.rs kernel/src/drivers/display/mod.rs
git commit -m "display: add software present path with fallback"
```

### Task 2: Self-test + QEMU marker

**Files:**
- Create: `kernel/src/drivers/display/present_selftest.rs` (or add to presenter.rs; keep files <500)
- Modify: `kernel/src/drivers/display/mod.rs`
- Modify: `xtask/src/qemu/mod.rs`

**Interfaces:**
- Produces: `GRAPHICS_PRESENT_OK` / `GRAPHICS_PRESENT_FAIL <reason>`.

- [ ] **Step 1: Add mock display device self-test**

Mock device owns `SurfaceBuffer` and `present_count`; implements `DisplayDevice`. Test: present_to_device composes pixels and increments present_count. Test: fallback returns false when no bootfb active (or simulate via helper logic).
- [ ] **Step 2: Wire marker**

Run self-test from `register()` after compositor test. Add expected/failure markers in xtask.
- [ ] **Step 3: Compile/check and commit**

Run kernel check and then commit.

### Task 3: Docs/checklist and full verification

**Files:**
- Modify: `docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md`
- Modify: `docs/internal/subsystems/drivers.md`

- [ ] **Step 1: Update docs/checklist honestly**
- [ ] **Step 2: Run lint/check/xtask test**
- [ ] **Step 3: Commit**
