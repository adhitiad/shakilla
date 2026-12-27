# TASK-19 Phase B Compositor + Frame Lifecycle Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a bounded software compositor (clipping, damage tracking, ordered layers) and frame lifecycle/stats for TASK-19 Phase B.

**Architecture:** Keep rendering software-only. A new `compositor` module provides `DamageRect`, borrowed `Layer` descriptors, and `compose()` that copies pixels into a target `Surface` with bounds clipping and damage union. A `FrameTracker` records monotonic frame durations and dropped frames using `perf::clock::now_ns()`. No heap allocation in compose.

**Tech Stack:** Rust `no_std` kernel, existing display `Surface`/`SurfaceInfo`/`SurfaceBuffer`, `perf::clock::now_ns()`, QEMU xtask markers.

**Spec:** `docs/superpowers/specs/2026-12-26-task-19-phase-b-compositor-design.md`

## Global Constraints

- No hand-written source file > 500 lines.
- No `unwrap()`/`expect()` in kernel/compatibility code.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` must pass with 0 warnings and 0 errors.
- `cargo run -p xtask -- test` must pass (QEMU exit 33 + required markers). Do not claim it works without running it.
- No silent out-of-bounds writes; invalid input returns explicit errors.
- Bounded memory: fixed max layers/samples; no heap allocation in compose path.

## Review Focus

- Clip correctness: source/dst rects partially/fully outside target must not write OOB and must not panic.
- Damage rect must equal the union of pixels actually drawn (or remain empty when nothing drawn).
- Layer order: later layers overwrite earlier layers in overlap.
- Frame stats: dropped frames counted; duration uses monotonic ns; no divide-by-zero.
- Self-tests deterministic, no physical display dependency, no global state leak.

---

### Task 1: Damage rect + bounded compositor

**Files:**
- Create: `kernel/src/drivers/display/compositor.rs`
- Modify: `kernel/src/drivers/display/mod.rs`
- Test: `kernel/src/drivers/display/compositor.rs` (self-test fn)

**Interfaces:**
- Consumes: `Surface`, `SurfaceInfo`, `Rect`, `Rgb`, `DisplayError`.
- Produces: `pub const MAX_LAYERS: usize = 8;`, `pub struct DamageRect`, `DamageRect::empty()`, `DamageRect::add_rect()`, `DamageRect::is_empty()`, `DamageRect::as_rect()`, `pub struct Layer<'a> { pub info: SurfaceInfo, pub bytes: &'a [u8], pub src: Rect, pub dst_x: usize, pub dst_y: usize }`, `pub fn compose(target: &mut Surface<'_>, layers: &[Layer<'_>]) -> Result<DamageRect, DisplayError>`.

- [ ] **Step 1: Create compositor module with DamageRect**

Implement `DamageRect` as optional bounds (min_x,min_y,max_x,max_y exclusive). Methods: `empty()`, `is_empty()`, `add_rect(rect)`, `as_rect() -> Option<Rect>`, `clamp_to(width,height)`.

- [ ] **Step 2: Implement clipped opaque blit/compose**

`Layer` borrows pixel bytes and `SurfaceInfo`. `compose` validates target/layer infos, rejects layers > MAX_LAYERS with `DisplayError::TooLarge` (or a clear existing error), iterates layers in order, clips each `src` rect to source bounds and destination to target bounds, copies pixels using `Surface::get_pixel`/`put_pixel` equivalent logic via `Surface` APIs (or direct byte copy when formats match and same bpp - optional small optimization; correctness first). Union drawn area into `DamageRect`.

- [ ] **Step 3: Add compositor self-test**

Add `pub(super) fn run_selftest() -> bool` (or `run()` printing marker) in compositor module; test: empty layers => empty damage; single layer copied; clipping at target edge; overlapping layers respect order; out-of-bounds src rejected/handled explicitly (no panic). Keep deterministic.

- [ ] **Step 4: Wire module export**

In `mod.rs` add `pub mod compositor;`.

- [ ] **Step 5: Compile check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 6: Commit**

```bash
git add kernel/src/drivers/display/compositor.rs kernel/src/drivers/display/mod.rs
git commit -m "display: add bounded software compositor"
```

### Task 2: Frame lifecycle/stats + QEMU marker

**Files:**
- Create: `kernel/src/drivers/display/frame.rs`
- Modify: `kernel/src/drivers/display/mod.rs`
- Modify: `kernel/src/drivers/display/selftest.rs` (or add compositor marker call)
- Modify: `xtask/src/qemu/mod.rs`

**Interfaces:**
- Consumes: `perf::clock::now_ns()`.
- Produces: `pub struct FrameStats` (frames_presented, frames_dropped, last_frame_ns, max_frame_ns, total_frame_ns), `pub struct FrameTracker`, `FrameTracker::new()`, `begin()`, `present()`, `drop_frame()`, `stats()`.

- [ ] **Step 1: Implement FrameTracker**

Use monotonic `now_ns()`. `begin()` stores start. `present()` computes duration, updates counters/max/total and fixed sample ring (32) for p50/p95. `drop_frame()` increments dropped. No alloc.

- [ ] **Step 2: Add frame/compositor marker self-test**

Add self-test that exercises FrameTracker (begin/present/drop gives expected counters) and compositor damage/order using off-screen `SurfaceBuffer`s. Print `GRAPHICS_COMPOSITOR_OK` / `GRAPHICS_COMPOSITOR_FAIL <reason>`.

- [ ] **Step 3: Wire into register() and xtask markers**

Call compositor self-test from `display::register()` after existing surface self-test. Add `GRAPHICS_COMPOSITOR_OK` to expected markers and `GRAPHICS_COMPOSITOR_FAIL` to failure markers.

- [ ] **Step 4: Compile check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 5: Commit**

```bash
git add kernel/src/drivers/display/frame.rs kernel/src/drivers/display/mod.rs kernel/src/drivers/display/selftest.rs kernel/src/drivers/display/compositor.rs xtask/src/qemu/mod.rs
git commit -m "display: add frame lifecycle stats and compositor self-test"
```

### Task 3: Docs/checklist and full verification

**Files:**
- Modify: `docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md`
- Modify: `docs/internal/subsystems/drivers.md` (minimal)

- [ ] **Step 1: Update TASK-19 checklist minimally**

Mark done only Phase B items actually delivered: basic compositor with clipping/damage tracking/bounded allocation; frame lifecycle/presentation queue behavior measurable (frame time + dropped frames). Do not mark GPU/multi-GPU/accel/fallback evidence beyond software.

- [ ] **Step 2: Run lint**

Run: `cargo run -p xtask -- lint`
Expected: PASS.

- [ ] **Step 3: Run kernel check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 4: Run boot test**

Run: `cargo run -p xtask -- test`
Expected: QEMU exit 33; serial contains `GRAPHICS_SURFACE_OK`, `GRAPHICS_COMPOSITOR_OK`, `FRAMEBUFFER_OK`, `USER_EXIT_OK`.

- [ ] **Step 5: Commit**

```bash
git add docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md docs/internal/subsystems/drivers.md
git commit -m "docs: record TASK-19 phase B compositor evidence"
```
