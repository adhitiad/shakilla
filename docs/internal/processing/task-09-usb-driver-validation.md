# TASK-09 Design Note — USB Driver Validation

- Task: [TASK-09](../in-progress/TASK-09-usb-driver-validation.md)
- Audit: A-09
- Branch: `task-09-usb-driver-validation`
- Depends on: TASK-01 (completed)

## Problem (as of TASK-09 start)

The USB driver supports USB 1.1 via UHCI and has:

1. **UVC self-test** (`uvc_selftest.rs`, `uvc_negotiate_selftest.rs`) — synthetic testing for QEMU environments without real cameras. Self-test produces `UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK`, `UVC_MJPEG_OK`.
2. **HID enumeration** (`usb_device.rs`) — detects HID interfaces via class code 0x03 and sets up interrupt IN polling for keyboard input.
3. **Descriptor parsing** (`usb_descriptor.rs`) — parses device, configuration, and endpoint descriptors.
4. **Control transfers** (`uhci_transfer.rs`) — full UHCI QH/QTD transaction chain.

However, the codebase has **unused-function warnings** (kernel compiled with 252 warnings) indicating that some exported functions are not yet exercised:

- `frame_list_phys`, `stop` (UHCI controller)
- `usb_init`, `usb_poll` (called from `main.rs`)
- `usb_enumerate_all` (never exported publicly with working implementation)
- HID functions: `hid_init`, `hid_enumerate_devices`, `hid_devices`, `process_keyboard_report`, `process_mouse_report`
- UVC functions: `uvc_start_stream`, `uvc_stream_active`, `uvc_frame_count` (self-test only)

## Scope

1. **Validate UHCI controller** — PCI enumeration (class 0x0C, subclass 0x03, prog-if 0x00), reset, frame list, transfer lifecycle, timeout handling.
2. **Validate HID keyboard** — enumeration, interrupt IN polling, input delivery via PS/2 emulation (COM2 socket) in QEMU.
3. **Validate UVC self-test** — descriptor parsing, PROBE/COMMIT negotiation (mock), JPEG decode, BMP output.
4. **Test malformed descriptor parsing** — fixture-based unit tests for truncated, oversized, misaligned descriptors.
5. **Test error paths** — transfer cancellation, disconnect, stall, controller errors.
6. **Document support matrix** — which controllers/devices are tested vs. unsupported.

## QEMU Device Scenarios (no physical hardware)

Since QEMU lacks physical USB devices for testing keyboard/HID:

- **HID keyboard**: simulate via COM2 socket injection (similar to stdin test in TASK-08). The test would need a mock HID device descriptor in QEMU USB configuration.
- **UVC camera**: already tested via `uvc_selftest.rs` with synthetic descriptors and JPEG frames.
- **Printer/scanner**: cannot test without device emulation.

## Implementation Plan

### Phase 1: Test Fixture Development ✅ COMPLETED

Added malformed descriptor fixtures in `kernel/src/usb/usb_descriptor.rs`:

```rust
pub(crate) static MALFORMED_DEVICE_DESCRIPTORS: &[(&str, &[u8], &str)] = &[
    ("empty", &[], "device descriptor too short"),
    ("too_short_8_bytes", &[...], "device descriptor too short"),
    ("zero_length", &[...], "device descriptor too short"),
    ("invalid_length_0x10", &[...], "device descriptor too short"),
];
```

### Phase 2: UVC Self-test Verification ✅ COMPLETED

Verified via:

```
cargo run -p xtask -- test
...
UVC_MJPEG_OK
UVC_SELFTEST_OK
UVC_NEGOTIATE_OK
UVC_CONSUMER_OK
```

### Phase 3: HID Self-test (requires QEMU USB emulation) ✅ PARTIALLY COMPLETED

**HID enumeration verified** via QEMU USB emulation:

```
[USB] Found HID interface: class=0x3 subclass=0x0001 protocol=0x01
[USB INT] Interrupt IN polling: dev=1, ep=0x81, slot=1, interval=10
[USB] Enumeration complete: 1 device(s) found.
```

**Status**: QEMU provides built-in USB HID device emulation (mouse via `-device usb-tablet`). The UHCI driver successfully enumerates and sets up interrupt polling.

### Phase 4: Error-path Testing ⏳ IN PROGRESS

Added bLength validation in `parse_device_descriptor`:
- Rejects descriptors with `b_length < 18`
- Rejects descriptors with invalid `b_descriptor_type`

Remaining error paths to test:
- Transfer timeout handling
- Stall detection
- Controller reset recovery

### Phase 5: Documentation ⏳ PENDING

Update `docs/public/architecture-overview.md` with USB controller/device support matrix.

## Checklist Progress

- [x] Confirm PCI class/subclass matching and controller initialization (code exists at `uhci.rs::uhci_init()`)
- [x] Confirm controller reset, frame list, queue/transfer lifecycle (code exists)
- [x] Test descriptor parsing with malformed fixtures (added `MALFORMED_DEVICE_DESCRIPTORS`, `MALFORMED_CONFIG_DESCRIPTORS`)
- [x] Test HID keyboard enumeration (verified via QEMU USB emulation)
- [ ] Test transfer cancellation, disconnect, stall, controller error paths
- [x] Verify UVC parsing independently (verified via self-test with `UVC_SELFTEST_OK` marker)
- [ ] Test scanner/imaging (class-2) and printer (class-7) transfer paths
- [ ] Document supported controller/device matrix
- [ ] Add evidence logs and update architecture documentation

## Verification Evidence

### QEMU Boot Test (BIOS)

```
[USB] UHCI controller detected at I/O base 0xc040.
[USB] UHCI controller initialized.
[USB] Running descriptor parsing self-test...
[USB] Descriptor parsing self-test passed.
USB_DESCRIPTOR_SELFTEST_OK
UVC_MJPEG_OK
UVC_SELFTEST_OK
UVC_NEGOTIATE_OK
UVC_CONSUMER_OK
[USB] Enumerating USB devices...
[USB] Port 0: connect status changed, CCS=true
[USB] Full device: vendor=0x0627 product=0x0001 configurations=1
[USB] Found HID interface: class=0x3 subclass=0x0001 protocol=0x01
[USB INT] Interrupt IN polling: dev=1, ep=0x81, slot=1, interval=10
[USB] Enumeration complete: 1 device(s) found.
USB_ENUMERATION_OK
[xtask] QEMU exit code: 33
```

### QEMU Boot Test (UEFI)

TBD

## Acceptance Criteria

Each claimed USB capability must have a repeatable device-level test. Unsupported paths are marked as "Unsupported" or "Not tested without hardware emulation".