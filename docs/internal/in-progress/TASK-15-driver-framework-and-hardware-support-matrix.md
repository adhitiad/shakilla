# TASK-15 — Driver Framework and Hardware Support Matrix

- Priority: P1
- Status: Not started
- Evidence: docs/public/architecture-overview.md (Boot flow, Console, Keyboard, USB); docs/public/api-reference.md (Not implemented)
- Depends on: TASK-01, TASK-05, TASK-09, TASK-10

## Objective

Replace ad hoc, device-specific growth with a documented driver framework and a hardware support matrix. Add drivers incrementally, with lifecycle and hardware tests for each supported device class. “Complete drivers like Windows” is not an acceptance criterion; Windows has a broad vendor and device ecosystem that cannot be declared supported as one task.

## Current baseline and gap

The repository contains code for a VGA text console, PS/2 input, PCI configuration-space enumeration, and a UHCI/USB path with HID-related code. The public architecture/API documentation does not establish broad end-to-end support for storage controllers, networking, modern USB xHCI, accelerated graphics, audio, power management or the full range of real hardware. A source file or crate in Cargo.lock is not proof of a working driver.

## Scope

### Driver model
- Define device, bus, driver, device ID matching, probe, initialize, start, stop, suspend, resume, remove and error-recovery lifecycle.
- Define resource ownership for MMIO, I/O ports, IRQ/MSI/MSI-X, DMA buffers, memory mapping and device reset.
- Establish safe abstractions for interrupt context, deferred work, locking, timeouts, cancellation and device removal.
- Define DMA addressability, cache-coherency assumptions and IOMMU readiness; never assume a physical address is automatically a valid DMA address.
- Define driver logging, tracing, capability reporting and fault isolation boundaries.
- Keep unsafe hardware access isolated and reviewed; do not invent a generic abstraction that obscures controller-specific requirements.

### Hardware discovery and staged driver coverage

Maintain a matrix with exact vendor/device IDs, emulated/physical device, bus, driver, supported features, unsupported features and test evidence. Evaluate at least:

- Firmware/platform discovery: ACPI tables, interrupt routing, timers and power-state information.
- Storage: virtio-blk for deterministic virtual tests, then AHCI/SATA and NVMe as independently scoped drivers; filesystem support is coordinated with TASK-07. TASK-15 owns the device driver and transport; TASK-18 owns the block request queue, cache and I/O scheduling above that driver.
- Networking: virtio-net first for QEMU validation, followed by a separately selected physical NIC family and a documented network stack.
- USB: validate existing UHCI path through TASK-09; design xHCI as a separate modern-controller milestone. HID keyboard/mouse and storage devices require independent tests.
- Display/graphics: establish a low-level framebuffer/display driver contract and select one virtual GPU (for example virtio-gpu) or a documented physical GPU target. TASK-15 owns discovery, device lifecycle, memory/IRQ/DMA integration and low-level command transport; TASK-19 owns surfaces, software composition, presentation policy and the graphics pipeline above the driver. Text VGA output is not accelerated graphics.
- Audio, camera/video, and power/thermal management only after the driver model, interrupts, DMA and device lifecycle are stable.

### Quality and safety
- Require per-driver probe/remove, timeout, reset, disconnect, malformed response and failure-path tests.
- Define whether a device is supported in QEMU, on specific physical hardware, or both.
- Require third-party firmware and microcode to be separately licensed and listed; do not bundle binary blobs without explicit redistribution rights.

## Checklist

- [ ] Document driver object model, lifecycle, resource ownership and concurrency rules.
- [ ] Document PCI/firmware discovery and the interrupt routing model.
- [ ] Add a versioned device support matrix with vendor/device IDs and evidence level.
- [ ] Define DMA allocation, mapping, cache-coherency and buffer ownership rules.
- [ ] Define interrupt registration, deferred work, timeout and cancellation primitives.
- [ ] Add deterministic QEMU virtio-blk and virtio-net test devices as first new driver targets.
- [ ] Validate existing VGA, PS/2, PCI and UHCI/HID paths against the new lifecycle contract.
- [ ] Separate xHCI, AHCI/NVMe, graphics/GPU, audio and power-management milestones by hardware target.
- [ ] Add per-driver success, malformed-input, timeout, reset and removal tests.
- [ ] Record physical-device tests separately from emulator tests.
- [ ] Audit firmware, microcode and vendor code/assets for redistribution permission.
- [ ] Update public architecture and support documentation only after end-to-end tests pass.

## Acceptance criteria

- Driver lifecycle and resource ownership contracts are documented and reviewed.
- Every driver marked Supported in the matrix has a repeatable QEMU or named physical-device test, including failure-path coverage.
- DMA, interrupts, device teardown and timeout behavior do not corrupt kernel memory or hang the system in tested scenarios.
- QEMU virtual block and network drivers reach a defined minimal functional milestone, or a documented blocker and follow-up task is recorded.
- Unsupported hardware classes remain explicitly marked Unsupported or Planned; source presence is never treated as support.

## Out of scope

- Universal support for every Windows driver, vendor device, GPU or peripheral.
- Binary Windows driver compatibility, WDM/KMDF compatibility, or plug-and-play parity.
- Treating USB camera parsing as proof of physical UVC streaming.
- Claiming GPU compute or 3D acceleration before a concrete device driver, command submission model and conformance tests exist.
