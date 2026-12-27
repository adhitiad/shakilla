# TASK-19 Phase C — Present Path + Fallback (Design)

**Date:** 2026-12-26
**Status:** Proposed (user: lanjut Fase C, minimal tapi advance, sederhana)
**Scope:** Phase C only (software present path)

## Goal

Provide one real end-to-end software path: layers -> compose -> target surface -> display present(), with explicit fallback when no display/device present is available. Deterministic self-test, no GPU.

## Approach

1. `kernel/src/drivers/display/presenter.rs`
   - `pub fn compose_to_surface(target: &mut Surface<'_>, layers: &[Layer<'_>]) -> Result<DamageRect, DisplayError>` thin wrapper (or reuse compose) and `present_damage(device: &mut dyn DisplayDevice/impl, layers...)`-style helper kept simple.
   - Simpler concrete API:
     - `pub fn render_frame(target: &mut Surface<'_>, layers: &[Layer<'_>]) -> Result<DamageRect, DisplayError>` (compose only).
     - `pub fn present_frame<D: DisplayDevice>(device: &mut D, scratch: &mut SurfaceBuffer, layers: &[Layer<'_>]) -> Result<FramePresentResult, DisplayError>` where result contains damage + presented flag. It composes into scratch, copies/blits into device surface (or composes directly into device surface), then calls `present()`.
   - Fallback: `try_present_boot_framebuffer(layers)` returns `Ok(false)` when no active boot framebuffer; does not panic.
2. Self-test uses mock/off-screen display device implementing `DisplayDevice` (no physical display) + verifies present called and pixels match; also verifies fallback/no-device path returns false.
3. Marker `GRAPHICS_PRESENT_OK/FAIL`.

## Non-goals
- No window manager, no vsync, no GPU.
- No stealing bootfb ACTIVE in destructive way; use controlled access.

## Verification
- lint, kernel check 0 warning/error, xtask --test with marker.
