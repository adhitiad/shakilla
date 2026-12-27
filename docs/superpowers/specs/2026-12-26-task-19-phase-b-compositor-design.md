# TASK-19 Phase B — Compositor + Frame Lifecycle (Design)

**Date:** 2026-12-26
**Status:** Proposed (user asked to proceed subagent-driven)
**Scope:** TASK-19 Phase B only (software-only)

## Goal

Add a small software compositor (bounded layers, clipping, damage tracking) and a frame lifecycle/stats path with measurable frame time and dropped-frame behavior. No window manager, no GPU.

## Non-goals

- No real window manager/shell/input focus.
- No alpha blending / GPU / virtio-gpu.
- No unbounded heap allocation in composition path.
- No TASK-23 GUI integration yet (Phase C).

## Approach

1. `kernel/src/drivers/display/compositor.rs`
   - `DamageRect` (optional inclusive-exclusive bounds) with `empty()`, `add_rect()`, `clamp_to()`, `is_empty()`, `as_rect()`.
   - `Layer<'a>`: borrowed source bytes + `SurfaceInfo` + src rect + dst position; validated at compose time.
   - `MAX_LAYERS = 8`.
   - `compose(target: &mut Surface, layers: &[Layer<'_>]) -> Result<DamageRect, DisplayError>`: clears damage to empty, draws layers in order (opaque copy, pixel format converted via `Rgb`), clips source/dst to target bounds, unions actual drawn area into damage. No alloc.
   - `blit_opaque(target: &mut Surface, layer: &Layer<'_>) -> Result<Option<Rect>, DisplayError>` helper.
2. `FrameStats`: `frames_presented`, `frames_dropped`, `last_frame_ns`, `total_frame_ns`, `max_frame_ns`, fixed-size sample ring (32) for p50/p95 calculation.
   - `FrameTracker::begin(now_ns)`, `present(now_ns)`, `drop_frame()`; computes duration from monotonic `perf::clock::now_ns()`.
3. Self-test `run_compositor_selftest()` in `selftest.rs` or `compositor_selftest.rs` (keep files <500) called from display `register()`; prints `GRAPHICS_COMPOSITOR_OK` / `GRAPHICS_COMPOSITOR_FAIL <reason>`.
4. Wire marker in xtask. Update TASK-19 checklist minimally.

## Invariants

- Bounds checked; no silent OOB.
- No unwrap/expect.
- Bounded memory: fixed layer limit, fixed sample ring, no heap in compose.
- Deterministic tests independent of physical display.

## Verification

- `cargo run -p xtask -- lint`
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` (0 warnings/errors)
- `cargo run -p xtask -- test` (QEMU exit 33; markers include `GRAPHICS_SURFACE_OK`, `GRAPHICS_COMPOSITOR_OK`, existing required markers)
