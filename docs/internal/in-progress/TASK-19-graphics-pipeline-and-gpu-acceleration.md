# TASK-19 — Graphics Pipeline and GPU Acceleration

- Priority: P2
- Status: In progress (Phase A-C software display path, Phase D0 software-only GPU contract prep, Phase D1 virtio-gpu 2D command-path self-test, Phase D2 virtio-gpu 2D scanout present integration with fallback, and Phase E minimal display/GPU reporting landed; virgl/3D acceleration not started)
- Depends on: TASK-14, TASK-15, TASK-17

## Objective

Establish a testable display and graphics architecture, beginning with a correct software-rendering path and progressing to a selected virtual or physical GPU. Separate display output, composition, rendering APIs and hardware acceleration so each capability can be measured and reported accurately.

## Current baseline and gap

The documented baseline includes a bootloader framebuffer and VGA text console, plus a UVC preview rendered as a VGA text-mode colour mosaic. This is not a general desktop compositor, accelerated 2D/3D renderer or GPU compute runtime. TASK-15 owns the display/GPU driver framework and selected device support; this task owns the graphics pipeline above that driver interface.

## Scope

### Display and rendering architecture
- Define display-device discovery, framebuffer metadata, pixel formats, stride, modes, ownership and safe mapping.
- Define a display backend contract with explicit capabilities such as framebuffer presentation, page flipping, vertical synchronization and hardware cursor; do not expose unsupported features.
- Build a basic software renderer/compositor first, with surfaces, clipping, damage regions, composition order and bounded memory use.
- Define a frame lifecycle and presentation queue with measurable frame-time and dropped-frame behavior.
- Keep display/input/window-management policy modular; a complete desktop shell is not required for the first graphics milestone.

### GPU acceleration
- Select one emulator-friendly target (for example virtio-gpu) after TASK-15's device lifecycle, interrupt, memory mapping and DMA contracts are ready.
- Define command submission, fences/synchronization, buffer allocation/lifetime, mapping, reset and device-loss recovery for the chosen GPU.
- Validate command buffers and all user-provided offsets, lengths and resource handles before device submission.
- Implement accelerated 2D operations before considering 3D APIs; introduce 3D only with a specific API and device target.
- Keep a reliable software-rendering fallback and avoid treating framebuffer access as proof of GPU acceleration.
- Detect multiple GPUs and distinct VRAM banks if present; report VRAM size per GPU and keep allocation pools, command queues and fences per device. Multi-GPU presentation and cross-GPU buffer sharing are not required; fallback to a single GPU plus software renderer when multiple devices are detected.

### Validation and performance
- Add deterministic image/surface tests for clipping, blending, pixel formats, stride, bounds, resize and damage tracking.
- Measure frame time, p50/p95 latency, dropped frames, composition cost, memory bandwidth and CPU utilization through TASK-17.
- Test on a named QEMU virtual GPU profile first, then list physical devices individually with driver/firmware/feature evidence.
- Keep GPU capability reporting separate from CPU SIMD support in TASK-16.

## Checklist

- [x] Document display, surface, buffer and presentation contracts. (Phase A: `SurfaceBuffer`/`MAX_SURFACE_BYTES` + display contract code; evidence note below.)
- [x] Establish a framebuffer software-rendering path with bounds and pixel-format tests. (Phase A: off-screen bounds/pixel-format/stride tests in `selftest.rs`.)
- [x] Implement a basic compositor with clipping, damage tracking and bounded allocation. (Phase B: `compositor.rs` bounded ordered layers/clipping/damage union, no compose heap allocation; `GRAPHICS_COMPOSITOR_OK` self-test.)
- [x] Add frame lifecycle/stats with measurable frame time and dropped-frame counting (software path). (Phase B: `FrameTracker`/`FrameStats`, fixed 32-sample window, monotonic `now_ns()`; no GPU presentation queue.)
- [x] Add software present path (compose -> `DisplayDevice` -> `present()`) with explicit fallback when no boot framebuffer is active. (Phase C: `presenter.rs` `present_to_device`/`try_present_boot_framebuffer`, mock/off-screen self-test; `GRAPHICS_PRESENT_OK` marker; no GPU/virtio-gpu.)
- [x] Add reproducible off-screen rendering tests independent of physical display output. (Phase A: deterministic `GRAPHICS_SURFACE_OK` self-test, no physical display.)
- [x] Define buffer lifetime, synchronization and device-loss behavior for GPU submissions. (Phase D0 prep: bounded software-only `gpu_contract` resource table/fence queue/device-loss state + self-test; no virtio-gpu hardware submission.)
- [x] Integrate one selected virtual GPU (virtio-gpu 2D, QEMU) through TASK-15's driver interface. (Phase D1/D2: virtio-gpu 2D command path + scanout present; virgl/3D not implemented.)
- [x] Add multi-GPU detection/reporting (minimal): enumerate bootfb/virtio-gpu as separate devices, report per-device VRAM as unavailable (not exposed), select single active device and report fallback when multiple devices present. (No per-device VRAM banks/queues for multiple real GPUs; QEMU single-active-device evidence only.)
- [x] Add command/resource validation and malformed-input tests before hardware submission. (Phase D0 prep: validated command/resource/fence contract rejects invalid handle/size/offset/out-of-slots and marks device-lost fallback; no hardware submission.)
- [x] Add accelerated 2D path after stable software reference path (virtio-gpu 2D transfer/flush/scanout present in QEMU). Not a 3D/virgl acceleration claim.
- [x] Keep software fallback behavior covered by tests. (presenter selftest: no-device fallback + compose-error no-present; runtime fallback virtio-gpu then bootfb.)
- [ ] Measure frame-time distributions and CPU/GPU utilization where available. (FrameTracker computes p50/p95 in selftest; no GPU utilization counters and no per-frame CPU utilization wired into TASK-17 report path yet.)
- [x] Document QEMU and named physical GPU support separately; update public claims only with end-to-end evidence. (see "Support matrix" below; no physical-GPU evidence.)

## Phase A evidence (2026-12-26)

- Scope delivered (Phase A only): owned off-screen `SurfaceBuffer` with bounded allocation (`MAX_SURFACE_BYTES = 64 * 1024 * 1024`, `DisplayError::TooLarge`), and deterministic off-screen self-test (`kernel/src/drivers/display/selftest.rs`) covering invalid geometry, too-large rejection, RGB/BGR/Gray roundtrip, bounds checks, stride padding, and zero-size rect no-op. No compositor, damage tracking, frame queue, GPU/virtio-gpu, multi-GPU, perf measurement, or public support claim.
- Markers: success `GRAPHICS_SURFACE_OK`; failure `GRAPHICS_SURFACE_FAIL <reason>` (wired in `xtask/src/qemu/mod.rs` expected/failure markers).
- Commands / results (run 2026-12-26, dirty worktree; unrelated modified files present, not touched):
  - `cargo run -p xtask -- lint` — **PASS** (`[lint] checked 244 source files: OK`, exit 0). Note: unrelated dirty `xtask/src/build.rs` emitted 6 compile warnings while building xtask; lint result itself passed.
  - `cargo check -p shakilla-kernel --target x86_64-unknown-none` — **compiled (exit 0) but NOT clean**: 2 warnings from unrelated dirty `kernel/src/loader/map.rs` (`span`, `page_span` unused). 0 errors. No warnings/errors from `kernel/src/drivers/display/*`. Does not satisfy the 0-warning rule because of unrelated dirty file.
  - `cargo run -p xtask -- test` — **NOT VERIFIED (QEMU did not run)**. Kernel/image build completed (same 2 unrelated `loader/map.rs` warnings), then xtask selected WSL QEMU path and exited `0xffffffff` before boot markers. No serial markers observed (`GRAPHICS_SURFACE_OK` / `FRAMEBUFFER_OK` / `USER_EXIT_OK` not observed). Not boot proof; blocker appears environment/WSL-QEMU execution plus dirty-worktree warning noise.

## Phase B evidence (2026-12-26)

- Scope delivered (Phase B only): bounded software compositor (`DamageRect`, ordered `Layer`s, `compose()` clipping/damage union, `MAX_LAYERS=8`, no compose heap allocation) and frame lifecycle stats (`FrameTracker`/`FrameStats`, fixed 32-sample window, dropped-frame counter, monotonic `now_ns()`). Self-tests run at display register and print `GRAPHICS_COMPOSITOR_OK` / `GRAPHICS_COMPOSITOR_FAIL <reason>`. No GPU/virtio-gpu, multi-GPU, accelerated 2D, device-loss/command validation for GPU, or perf claims beyond software/QEMU evidence.
- Markers: `GRAPHICS_SURFACE_OK`, `GRAPHICS_COMPOSITOR_OK` (and failures `GRAPHICS_SURFACE_FAIL` / `GRAPHICS_COMPOSITOR_FAIL`).
- Commands / results (run 2026-12-26, dirty worktree with many unrelated modified files; only docs changed for this task):
  - `cargo run -p xtask -- lint` — **PASS** (`[lint] checked 246 source files: OK`, exit 0).
  - `cargo check -p shakilla-kernel --target x86_64-unknown-none` — **PASS** (exit 0, `Finished dev profile`; no `warning:`/`error:` lines). 0 warnings, 0 errors.
  - `cargo run -p xtask -- test` — **NOT FULLY PASSING in this dirty worktree** (exit 1, QEMU exited 1; expected 33). Serial log observed `GRAPHICS_SURFACE_OK` and `GRAPHICS_COMPOSITOR_OK` (also `USB_ENUMERATION_OK`, `DRIVER_MODEL_OK`, `VIRTIO_BLK_OK`, `AHCI_OK`, `NVME_OK`, `AUDIO_OK`), but ended after `AUDIO_OK` and did **not** show `FRAMEBUFFER_OK` or `USER_EXIT_OK`. Not attributable to docs-only changes; run was contaminated by unrelated dirty kernel/xtask/userland modifications present in the worktree. Not boot proof for full suite.

## Phase C evidence (2026-12-26)

- Scope delivered (Phase C only): software present path (`presenter.rs`) composes layers into a `DisplayDevice` and calls `present()` only after successful compose; `try_present_boot_framebuffer()` returns `Ok(false)` when no boot framebuffer is active (explicit fallback). Self-test uses an off-screen/mock device (no physical display corruption) and covers compose+present, compose-error does not present, and no-device fallback. `register()` prints `GRAPHICS_PRESENT_OK` / `GRAPHICS_PRESENT_FAIL <reason>`. No GPU/virtio-gpu, multi-GPU, accelerated 2D, or performance claims.
- Markers: `GRAPHICS_PRESENT_OK` (failure: `GRAPHICS_PRESENT_FAIL <reason>`), in xtask expected/failure marker lists.
- Commands / results (run 2026-12-26, dirty worktree with many unrelated modified/untracked files; only the two docs in this task were changed by this step):
  - `cargo run -p xtask -- lint` — **PASS** (`[lint] checked 247 source files: OK`, exit 0).
  - `cargo check -p shakilla-kernel --target x86_64-unknown-none` — **PASS** (exit 0, `Finished dev profile`; 0 warnings, 0 errors).
  - `cargo run -p xtask -- test` — **PASS** (xtask: "test passed: all markers present, exit code 33 (reboot-persist verified)"; QEMU exit 33). `GRAPHICS_PRESENT_OK` is in the xtask expected-marker set and xtask reported all markers present. Run occurred on the same dirty worktree (unrelated changes present); result is real QEMU boot evidence but not a clean-worktree claim.

## Phase D0 evidence (2026-12-27)

- Scope delivered (Phase D0 prep only): bounded, software-only GPU command/resource/fence validation contract (`kernel/src/drivers/display/gpu_contract/`) with fixed-capacity resource table/fence queue, explicit `GpuError` validation (invalid handle/size/offset, out-of-slots, unsupported), device-loss state/propagation, and deterministic self-test wired in display registration. Markers: success `GRAPHICS_GPU_CONTRACT_OK`; failure `GRAPHICS_GPU_CONTRACT_FAIL <reason>` (xtask expected/failure markers). This is **not** a virtio-gpu driver, not hardware command submission, and not GPU acceleration; virtio-gpu remains gated on TASK-15.
- Commands / results (run 2026-12-27, dirty worktree with many unrelated modified/untracked files; only the two docs in this task were changed by this step):
  - `cargo run -p xtask -- lint` — **PASS** (`[lint] checked 253 source files: OK`, exit 0).
  - `cargo check -p shakilla-kernel --target x86_64-unknown-none` — **PASS** (exit 0, `Finished dev profile`; 0 warnings, 0 errors).
  - `cargo run -p xtask -- test` (Task 3 rerun) — **NO BOOT EVIDENCE** (exit 1, env issue: monitor/stdin port conflict / WSL QEMU image lock on this machine; serial log empty). Not a code failure proof.
  - Prior boot evidence (Task 2, same code, 2026-12-27): `cargo run -p xtask -- test` **PASS** — QEMU exit 33, `GRAPHICS_GPU_CONTRACT_OK` present in serial, reboot-persist verified (`test passed: all markers present, exit code 33 (reboot-persist verified)`).

## Phase D1 evidence (2026-12-27)

- Scope delivered (Phase D1, virtio-gpu 2D command path on QEMU; **no virgl/3D accel**): extended `kernel/src/drivers/virtio/gpu.rs` with real 2D controlq commands: `RESOURCE_CREATE_2D` (B8G8R8A8_UNORM), `RESOURCE_ATTACH_BACKING` (1 DMA entry), `SET_SCANOUT`, `TRANSFER_TO_HOST_2D`, `RESOURCE_FLUSH` (64x64 deterministic pattern). Responses validated (`RESP_OK_NODATA` / `RESP_OK_DISPLAY_INFO`); failure prints `VIRTIO_GPU_2D_FAIL <reason>`. Marker: `VIRTIO_GPU_2D_OK` (expected) / `VIRTIO_GPU_2D_FAIL` (failure) in xtask.
- Commands / results (run 2026-12-27):
  - `cargo check -p shakilla-kernel --target x86_64-unknown-none` — **PASS** (0 warnings, 0 errors).
  - `cargo run -p xtask -- lint` — **PASS** (`[lint] checked 254 source files: OK`).
  - `cargo run -p xtask -- test` — **PASS** (QEMU exit 33, all markers present, reboot-persist verified). Serial included `VIRTIO_GPU_2D_OK` and `USER_EXIT_OK`. Not a GPU-acceleration/virgl claim.

## Phase D2 evidence (2026-12-27)

- Scope delivered (Phase D2, virtio-gpu 2D scanout present integration; **no virgl/3D accel**): presenter composes into fixed 64x64 scratch and presents to virtio-gpu 2D scanout (`TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH`) when available; fallback path remains (`present_with_fallback` tries virtio-gpu then boot framebuffer). Real QEMU self-test marker `VIRTIO_GPU_PRESENT_OK` / `VIRTIO_GPU_PRESENT_FAIL <reason>`.
- Commands / results (run 2026-12-27):
  - `cargo run -p xtask -- test` — **PASS** (QEMU exit 33, all markers present, reboot-persist verified). Serial included `GRAPHICS_PRESENT_OK`, `VIRTIO_GPU_2D_OK`, `VIRTIO_GPU_PRESENT_OK`, `USER_EXIT_OK`. Not a GPU-acceleration/virgl claim.

## Support matrix (QEMU vs physical)

| Target | Status | Evidence |
| --- | --- | --- |
| QEMU virtio-gpu (2D, no virgl/3D) | Tested (software + 2D command/scanout path) | `VIRTIO_GPU_2D_OK`, `VIRTIO_GPU_PRESENT_OK`, `GRAPHICS_REPORT_OK` in QEMU serial (exit 33, reboot-persist verified). |
| QEMU boot framebuffer (bootfb) | Tested (software present path/fallback) | `GRAPHICS_PRESENT_OK` / frame selftests in QEMU. |
| Physical GPU (named) | Not tested / no driver evidence | None. No VRAM size, no physical scanout, no hardware perf claim. |

## Phase E evidence (2026-12-27)

- Scope delivered (Phase E minimal, honest reporting): display/GPU report marker `GRAPHICS_REPORT_OK ... selected=... fallback=... vram_kib=unavailable` plus per-device `GRAPHICS_DEVICE` lines; multi-device case reports `GRAPHICS_GPU_FALLBACK` policy. No VRAM-size claim (not exposed by current minimal virtio-gpu driver). QEMU single-active-device evidence only; no physical-GPU proof.
- Commands / results (run 2026-12-27, custom ports due local port conflict):
  - `cargo run -p xtask -- test` — **PASS** (QEMU exit 33, all markers present, reboot-persist verified). Serial included `VIRTIO_GPU_PRESENT_OK`, `GRAPHICS_REPORT_OK devices=1 bootfb=0 virtio_gpu=1`, `USER_EXIT_OK`. Single-device QEMU evidence only.

## Acceptance criteria

- Software rendering/composition produces deterministic output for the documented formats and operations.
- The compositor handles bounds, clipping, resizing and resource exhaustion without corrupting kernel memory.
- At least one selected virtual GPU target reaches a repeatable, tested acceleration milestone before any GPU-acceleration claim is made.
- Device loss, malformed command/resource input and software fallback are tested for the implemented scope.
- Performance claims identify device, driver, workload, resolution and measurement method.

## Out of scope

- Universal GPU support or binary Windows graphics-driver compatibility.
- Claiming DirectX, Vulkan, OpenGL or WDDM compatibility without a separately scoped implementation and conformance suite.
- Treating CPU SIMD, a boot framebuffer or VGA text output as GPU acceleration.
- GPU general-purpose compute; that requires a separately defined device compute API/runtime after the graphics/device foundation is proven.
