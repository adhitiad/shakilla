# TASK-29 — Modern Graphics Driver

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-19 (software rendering), TASK-23 (windowing/GUI), TASK-15 (device framework)

## Objective

Define and implement Shakilla's modern graphics driver layer — a driver model that supports both software rendering (reference implementation) and hardware acceleration for selected virtual/physical GPUs. The driver must integrate with the PE subsystem and Windows compatibility layer, never claiming GPU support parity without executable evidence.

## Scope

- A graphics driver model that supports multiple GPU drivers
- Software rendering reference implementation (CPU-based)
- GPU driver interface with standardized operations
- Framebuffer abstraction for GUI windows
- 2D blitting and basic drawing primitives
- Support for VESA/VGA modes initially (for broad compatibility)
- Planned hardware drivers:
  - VirtIO-GPU (for QEMU/KVM virtual machines)
  - Simple PCI GPU (generic hardware detection)
  - Future: Intel i915, AMDGPU, NVIDIA Nouveau
- No 3D acceleration initially, no Vulkan/GL drivers initially
- No shader/compiler support initially, no advanced GPU memory management
- Integration with Windows-compatible APIs: NtGdi* functions, BitBlt, StretchBlt
- Support for multiple display monitors (basic)
- High DPI awareness for UI scaling

## Checklist

- [ ] Design the graphics driver model with driver interface and operations
- [ ] Implement software rendering reference implementation (CPU-based)
- [ ] Implement VESA/VGA framebuffer driver
- [ ] Design and implement VirtIO-GPU driver for QEMU
- [ ] Implement basic 2D drawing primitives (line, rectangle, text, bitmap)
- [ ] Implement double buffering for smooth updates
- [ ] Test software rendering with GUI applications
- [ ] Build the graphics driver and verify it loads in QEMU
- [ ] Run graphics tests and verify output markers (GFX_SW_OK, GFX_HW_OK, VID_OK)
- [ ] Update API reference with graphics API documentation
- [ ] Update architecture overview with graphics driver stack

## Acceptance criteria

The graphics driver model loads in QEMU, supports software rendering for GUI applications, and tests show all markers. Hardware drivers (VirtIO-GPU) demonstrate acceleration. No claim of "graphics driver support" is made until working executables demonstrate the features.

## Out of scope

3D graphics APIs (OpenGL/Vulkan/DirectX), shader compilation, advanced GPU memory management, multiple GPU support beyond basic detection, hardware video decoding, power management for GPUs, and general "graphics driver" claims without working executables.