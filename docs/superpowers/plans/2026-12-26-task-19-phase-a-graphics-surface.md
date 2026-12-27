# TASK-19 Phase A Graphics Surface Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an owned off-screen `SurfaceBuffer` and deterministic boot-verified surface self-test for TASK-19 Phase A.

**Architecture:** Keep `Surface` as a borrowed bounds-checked pixel view over `SurfaceInfo`; add a small owned heap-backed `SurfaceBuffer` that allocates validated pixel memory and hands out `Surface` views. Verify with an in-kernel self-test that prints a QEMU marker (no physical display dependency).

**Tech Stack:** Rust `no_std` kernel, `alloc` (`Box<[u8]>`), existing `drivers::display::contract`, QEMU xtask boot test.

**Spec:** `docs/superpowers/specs/2026-12-26-task-19-phase-a-graphics-surface-design.md`

## Global Constraints

- No hand-written source file > 500 lines.
- No `unwrap()`/`expect()` in kernel/compatibility code.
- `cargo check -p shakilla-kernel --target x86_64-unknown-none` must pass with 0 warnings and 0 errors.
- `cargo run -p xtask -- test` must pass (QEMU exit 33 + required markers). Do not claim it works without running it.
- No silent out-of-bounds writes; user/invalid input returns explicit errors.
- Bounded allocation for off-screen buffer (`MAX_SURFACE_BYTES = 64 * 1024 * 1024`).

## Review Focus

- Invalid geometry / overflow (`width*bytes_per_pixel`, `pitch*height`, `byte_len`) must return `DisplayError` (never panic/wrap).
- Oversized buffer request must return `DisplayError::TooLarge` (no unbounded heap alloc).
- Off-screen self-test must not touch boot framebuffer / physical display and must leave no global state behind.
- Pixel format tests must cover `Rgb`, `Bgr`, `Gray` representable behavior and stride handling.
- Marker wiring must include both success (`GRAPHICS_SURFACE_OK`) and failure (`GRAPHICS_SURFACE_FAIL`) so xtask catches regressions.

---

### Task 1: Owned off-screen surface buffer

**Files:**

- Create: `kernel/src/drivers/display/buffer.rs`
- Modify: `kernel/src/drivers/display/contract.rs`
- Modify: `kernel/src/drivers/display/mod.rs`

**Interfaces:**

- Consumes: `SurfaceInfo::validate()`, `Surface::new()`, `DisplayError`.
- Produces: `pub const MAX_SURFACE_BYTES: usize = 64 * 1024 * 1024;`, `pub struct SurfaceBuffer`, `SurfaceBuffer::new(info: SurfaceInfo) -> Result<Self, DisplayError>`, `SurfaceBuffer::info(&self) -> SurfaceInfo`, `SurfaceBuffer::as_surface(&mut self) -> Result<Surface<'_>, DisplayError>`, `SurfaceBuffer::as_bytes(&self) -> &[u8]`.

- [ ] **Step 1: Add the failing/compiling contract surface**

Add `DisplayError::TooLarge` to `contract.rs` (used by buffer). Create `buffer.rs` with `SurfaceBuffer` storing `info: SurfaceInfo` and `pixels: alloc::boxed::Box<[u8]>`.

- [ ] **Step 2: Implement `SurfaceBuffer::new`**

Validate `info` first. Compute `size = info.byte_len`; reject if `size == 0` or `size > MAX_SURFACE_BYTES` with `DisplayError::TooLarge`. Allocate zeroed bytes (`alloc::vec![0u8; size].into_boxed_slice()`). Return `Ok(Self { info, pixels })`.

- [ ] **Step 3: Implement view accessors**

`info()` returns copy. `as_surface()` returns `Surface::new(self.info, &mut self.pixels)`. `as_bytes()`/`as_bytes_mut()` expose backing bytes.

- [ ] **Step 4: Wire module export**

In `drivers/display/mod.rs` add `pub mod buffer;`. (`mod selftest;` is added in Task 2 when the file exists.)

- [ ] **Step 5: Compile check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 6: Commit**

```bash
git add kernel/src/drivers/display/buffer.rs kernel/src/drivers/display/contract.rs kernel/src/drivers/display/mod.rs
git commit -m "display: add owned off-screen surface buffer"
```

### Task 2: Deterministic off-screen self-test + QEMU marker

**Files:**

- Create: `kernel/src/drivers/display/selftest.rs`
- Modify: `kernel/src/drivers/display/mod.rs`
- Modify: `xtask/src/qemu/mod.rs`

**Interfaces:**

- Consumes: `SurfaceBuffer`, `SurfaceInfo`, `PixelFormat`, `Rect`, `Rgb`, `DisplayError`.
- Produces: `pub(super) fn run()` printing `GRAPHICS_SURFACE_OK` or `GRAPHICS_SURFACE_FAIL <reason>`; xtask expects/fails on those markers.

- [ ] **Step 1: Write the self-test**

Create `selftest.rs` with `pub(super) fn run()` that runs cases and logs:

- invalid geometry rejected (`width=0`, bad pitch, bad bpp, buffer too small).
- too-large rejected (`MAX_SURFACE_BYTES + 1` path via `SurfaceInfo { byte_len: MAX_SURFACE_BYTES + 1, ...valid... }`).
- Rgb/Bgr/Gray pixel roundtrip via `SurfaceBuffer` + `as_surface()`; Gray compares against `representable`.
- bounds: `put_pixel`/`get_pixel` out of bounds returns `Err(DisplayError::OutOfBounds)`; `fill_rect` out of bounds returns error and does not panic.
- stride: buffer with `pitch > width*bpp` writes/reads correct pixel and leaves padding byte untouched.
- clipping-style safety: zero-size rect is no-op.

Use helper `fn fail(reason: &'static str) -> bool` that prints `GRAPHICS_SURFACE_FAIL {reason}` and returns false. On full pass print `GRAPHICS_SURFACE_OK`.

- [ ] **Step 2: Run from display registration**

In `mod.rs` call `selftest::run();` near the start of `register()` (before the `adopted_window()` early return) so the off-screen test runs even without a boot framebuffer.

- [ ] **Step 3: Wire xtask markers**

In `xtask/src/qemu/mod.rs` add `"GRAPHICS_SURFACE_OK"` to `EXPECTED_MARKERS` and `"GRAPHICS_SURFACE_FAIL"` to `FAILURE_MARKERS`.

- [ ] **Step 4: Compile check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 5: Commit**

```bash
git add kernel/src/drivers/display/selftest.rs kernel/src/drivers/display/mod.rs xtask/src/qemu/mod.rs
git commit -m "display: add deterministic off-screen surface self-test"
```

### Task 3: Docs/checklist and full verification

**Files:**

- Modify: `docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md`
- Modify: `docs/internal/subsystems/drivers.md` (only if needed to mention surface buffer/self-test; keep minimal)

**Interfaces:**

- Produces: TASK-19 checklist reflects Phase A evidence honestly (only items actually done).

- [ ] **Step 1: Update TASK-19 checklist minimally**

Mark done only what Phase A actually delivers (contract doc exists in code/docs note, off-screen buffer/tests, deterministic off-screen tests). Do not mark compositor/GPU items done. Add a short "Phase A evidence" note with command/marker names.

- [ ] **Step 2: Run lint**

Run: `cargo run -p xtask -- lint`
Expected: PASS.

- [ ] **Step 3: Run kernel check**

Run: `cargo check -p shakilla-kernel --target x86_64-unknown-none`
Expected: PASS, 0 warnings, 0 errors.

- [ ] **Step 4: Run boot test**

Run: `cargo run -p xtask -- test`
Expected: QEMU exit 33; serial contains `GRAPHICS_SURFACE_OK` and `FRAMEBUFFER_OK` and `USER_EXIT_OK`.

- [ ] **Step 5: Commit**

```bash
git add docs/internal/in-progress/TASK-19-graphics-pipeline-and-gpu-acceleration.md docs/internal/subsystems/drivers.md
git commit -m "docs: record TASK-19 phase A surface evidence"
```
