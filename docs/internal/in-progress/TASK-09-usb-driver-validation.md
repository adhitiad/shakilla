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
- Keep printer/scanner device paths separate from HID and camera/UVC: scanners (USB class-2, image capture) and printers (USB class-7) each need their own enumeration, transfer and failure-path tests, not a reuse of the HID or UVC paths.
- Keep other USB device classes (game controllers, fingerprint/biometric readers, smart-card readers, YubiKey-class security tokens, and similar) separate from HID/UVC/printer/scanner classes; validate each class independently before marking it supported or listing it as planned.

## Checklist
- [ ] Confirm PCI class/subclass matching and controller initialization.
- [ ] Confirm controller reset, frame list, queue/transfer lifecycle, and timeout handling.
- [ ] Test device and configuration descriptor parsing with malformed fixtures.
- [ ] Test HID keyboard enumeration and input delivery in QEMU.
- [ ] Test transfer cancellation, disconnect, stall, and controller error paths.
- [ ] Verify UVC parsing independently; do not claim camera streaming without end-to-end frames.
- [ ] Test scanner/imaging (class-2) and printer (class-7) transfer paths; document supported/unsupported classes or mark Unsupported.
- [ ] Document supported controller/device matrix.
- [ ] Add evidence logs and update architecture documentation.

## Acceptance criteria
Each claimed USB capability has a repeatable device-level test. Unsupported paths are clearly marked.

## Out of scope
USB xHCI, broad non-USB hardware support, a general driver framework, and production camera streaming unless separately scoped. The broader driver architecture and hardware matrix belong to TASK-15.
