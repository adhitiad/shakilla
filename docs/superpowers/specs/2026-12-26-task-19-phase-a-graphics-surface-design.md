# TASK-19 Phase A — Software Surface Foundation (Design)

**Date:** 2026-12-26
**Status:** Approved by user (option 1, "lanjut Fase A")
**Scope:** TASK-19 Phase A only (A -> B -> C later)

## Goal

Add a deterministic, bounds-checked off-screen software rendering foundation on top of the existing display contract, with a QEMU-verified self-test marker. No GPU, no compositor, no window manager.

## Why

TASK-23 (windowing/GUI) needs a stable software surface/buffer contract. Current code has `Surface` (borrowed view) + boot framebuffer driver, but no owned off-screen buffer and no deterministic off-screen test marker.

## Non-goals (now)

- No compositor/damage/frame queue (Phase B).
- No bootfb present integration changes beyond keeping existing behavior (Phase C).
- No virtio-gpu/acceleration/multi-GPU (Phase D/E, gated on TASK-15).
- No blending/alpha/resize API.

## Approach

1. Add `SurfaceBuffer` (owned, heap-backed boxed slice, zeroed) in `kernel/src/drivers/display/buffer.rs`.
   - `new(info: SurfaceInfo) -> Result<Self, DisplayError>` validates `info`, rejects buffers larger than `MAX_SURFACE_BYTES` (64 MiB), allocates `info.byte_len` bytes.
   - `info() -> SurfaceInfo`, `as_surface(&mut self) -> Result<Surface<'_>, DisplayError>`, `as_bytes()/as_bytes_mut()`.
2. Keep `Surface`/`SurfaceInfo`/`DisplayError` behavior; small additions only if needed (e.g. `DisplayError::TooLarge`).
3. Add deterministic off-screen self-test in `kernel/src/drivers/display/selftest.rs` run from `display::register()` after boot framebuffer registration. Prints `GRAPHICS_SURFACE_OK` on pass, `GRAPHICS_SURFACE_FAIL <reason>` on fail.
4. Wire markers into `xtask/src/qemu/mod.rs` (expected/failure).
5. Update TASK-19 checklist/doc note minimally (mark Phase A items done when verified).

## Invariants / constraints

- No silent out-of-bounds writes; all errors explicit.
- No `unwrap`/`expect` in kernel code.
- 500-line limit per file.
- Bounded allocation (`MAX_SURFACE_BYTES`).
- Deterministic: tests do not depend on physical display output.

## Verification

- `cargo run -p xtask -- lint`
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` (0 warnings, 0 errors)
- `cargo run -p xtask -- test` (serial contains `GRAPHICS_SURFACE_OK` and existing markers; QEMU exit 33)
