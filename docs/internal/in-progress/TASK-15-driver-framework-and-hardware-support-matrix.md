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
- Storage: virtio-blk for deterministic virtual tests, then NVMe (including M.2 NVMe) and AHCI/SATA (including M.2 SATA) as independently scoped drivers for the multi-storage configuration (default: one M.2 NVMe + one M.2 SATA/AHCI device). Filesystem support is coordinated with TASK-07. TASK-15 owns the device driver and transport; TASK-18 owns the block request queue, cache and I/O scheduling above that driver.
- Storage matrix entries must record form factor (M.2 / U.2 / 2.5-inch), interface (NVMe over PCIe / AHCI over SATA), controller vendor/device ID, queue pair count, MSI-X vector count, and maximum transfer size per device.
- Multi-storage topology: detect and enumerate each storage controller independently; assign per-device IRQ/MSI-X vectors, DMA buffers, and queue pairs. Boot device selection is deferred to the bootloader menu (UEFI/BIOS) which presents all detected storage devices and allows the user to choose the boot target; this requires the bootloader to enumerate block devices before the kernel handoff.
- Networking: virtio-net first for QEMU validation, followed by a separately selected physical NIC family and a documented network stack.
- USB: validate existing UHCI path through TASK-09; design xHCI as a separate modern-controller milestone. HID keyboard/mouse and storage devices require independent tests.
- Display/graphics: establish a low-level framebuffer/display driver contract and select one virtual GPU (for example virtio-gpu) or a documented physical GPU target. TASK-15 owns discovery, device lifecycle, memory/IRQ/DMA integration and low-level command transport; TASK-19 owns surfaces, software composition, presentation policy and the graphics pipeline above the driver. Text VGA output is not accelerated graphics.
- Audio, camera/video, and power/thermal management only after the driver model, interrupts, DMA and device lifecycle are stable.

### Power management: sleep, lock, restart

Add ACPI-based power-state control so the OS can sleep, lock, and restart:

- ACPI table parsing (FADT, DSMT) to discover supported sleep states (S1, S3, S4/S5) and the reset register for restart.
- Driver lifecycle adds explicit `suspend` and `resume` hooks: every driver must quiesce its device on sleep and restore it on wake, with timeout and failure-path tests.
- System sleep path (tidur/suspend): save CPU/context state, flush storage caches, put devices into low-power states, enter the selected ACPI sleep state, and resume on wake event (keyboard, timer, power button).
- Workstation lock (kunci/lock) is owned by TASK-24; TASK-15 only provides the hardware power/reset primitives.
- Restart (restart/shutdown): use the ACPI reset register or PCI reset to reboot the machine cleanly; the block layer must flush all dirty pages before restart to avoid data loss.
- Define whether sleep/lock/restart is supported in QEMU, on specific physical hardware, or both; mark unsupported states explicitly.
- Printers and scanners (USB class-2 image-capture scanners, class-7 printers, and any other selected print/scan device class) only after the driver model, DMA and device lifecycle are stable; camera/UVC (TASK-09) stays separate from print/scan classes.
- Other selected peripherals — game controllers (USB HID / XInput-class), fingerprint and biometric readers, smart-card readers, YubiKey-class security tokens (HMAC/FIDO/OTP), serial/RS-232-style devices and other classic peripherals — only as independently scoped additions to the matrix, never as a lump "everything works" claim.
- Speech/voice I/O (ASR/TTS) is application/software-layer, not a driver class: it rides on audio devices (microphones/speakers) and on app-level code, so it is not a standalone matrix row — it is evaluated as a software scope built on audio device support, not as a hardware device class.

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
- [ ] Define and validate the networking stack as a separate concern from the virtio-net device driver: protocol/transport layer, socket/API surface and documented error handling — never mark networking Supported from device enumeration alone; each network device class requires its own end-to-end test.
- [ ] Validate existing VGA, PS/2, PCI and UHCI/HID paths against the new lifecycle contract.
- [ ] Separate xHCI, AHCI/NVMe, graphics/GPU, audio, power-management, printer/scanner and other-peripheral milestones by hardware target.
- [ ] Add NVMe and AHCI/SATA as independent storage drivers, testable together (default: one NVMe + one SATA device), each with its own queue pairs and MSI-X vectors.
- [ ] Define how the bootloader enumerates storage devices and presents the boot-device menu (UEFI/BIOS) so the user can select between two detected devices instead of a fixed default.
- [ ] Add printers and scanners to the matrix and evaluate them as their own device class, not folded into camera/UVC or generic USB.
- [ ] Add security tokens (YubiKey-class), fingerprint/biometric readers and smart-card readers to the matrix as their own device classes; evaluate game controllers, audio, thermal/power monitoring and other selected peripherals individually.
- [ ] Record speech/voice I/O as software-layer scope layered on audio device support, not as a driver device class.
- [ ] Add per-driver success, malformed-input, timeout, reset and removal tests.
- [ ] Record physical-device tests separately from emulator tests.
- [ ] Audit firmware, microcode and vendor code/assets for redistribution permission.
- [ ] Add ACPI power-state discovery (S1/S3/S4/S5) and reset register for restart.
- [ ] Add driver suspend/resume hooks to the lifecycle contract; test quiesce/restore per driver.
- [ ] Add system sleep path: save context, flush storage, low-power devices, ACPI sleep entry, wake on event.
- [ ] Add restart path: flush all dirty pages, invoke ACPI reset / PCI reset for clean reboot.
- [ ] Update public architecture and support documentation only after end-to-end tests pass.

## Acceptance criteria

- Driver lifecycle and resource ownership contracts are documented and reviewed.
- Every driver marked Supported in the matrix has a repeatable QEMU or named physical-device test, including failure-path coverage.
- DMA, interrupts, device teardown and timeout behavior do not corrupt kernel memory or hang the system in tested scenarios.
- QEMU virtual block and network drivers reach a defined minimal functional milestone, or a documented blocker and follow-up task is recorded.
- NVMe and AHCI/SATA storage drivers enumerate independently when both are present; each has validated queue pairs, MSI-X vectors and DMA buffers, and the bootloader menu can present both devices for boot-device selection.
- Unsupported hardware classes remain explicitly marked Unsupported or Planned; source presence is never treated as support.

## Out of scope

- Universal support for every Windows driver, vendor device, GPU or peripheral.
- Binary Windows driver compatibility, WDM/KMDF compatibility, or plug-and-play parity.
- Treating USB camera parsing as proof of physical UVC streaming.
- Claiming GPU compute or 3D acceleration before a concrete device driver, command submission model and conformance tests exist.
