# TASK-09 — USB Driver Validation

- Priority: P2
- Status: Not started
- Audit: A-09
- Depends on: TASK-01

## Objective
Establish which USB controller and device classes are actually initialized and functional, then test them before documenting support.

## Scope
- Trace PCI discovery, UHCI controller initialization, transfer scheduling, descriptor parsing, HID, and UVC integration.
- Identify supported USB versions/controllers and unsupported hardware.
- Record USB-specific lifecycle, DMA, interrupt and device-removal requirements as input to the broader driver model in TASK-15.
- Add QEMU device scenarios for enumeration and transfer success/failure.
- Keep camera/UVC support separate from keyboard/HID support.

## Checklist
- [ ] Confirm PCI class/subclass matching and controller initialization.
- [ ] Confirm controller reset, frame list, queue/transfer lifecycle, and timeout handling.
- [ ] Test device and configuration descriptor parsing with malformed fixtures.
- [ ] Test HID keyboard enumeration and input delivery in QEMU.
- [ ] Test transfer cancellation, disconnect, stall, and controller error paths.
- [ ] Verify UVC parsing independently; do not claim camera streaming without end-to-end frames.
- [ ] Document supported controller/device matrix.
- [ ] Add evidence logs and update architecture documentation.

## Acceptance criteria
Each claimed USB capability has a repeatable device-level test. Unsupported paths are clearly marked.

## Out of scope
USB xHCI, broad non-USB hardware support, a general driver framework, and production camera streaming unless separately scoped. The broader driver architecture and hardware matrix belong to TASK-15.
