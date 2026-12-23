# TASK-50 — USB Printer and Scanner Support (physical device)

- Priority: P2
- Status: Not started — blocked on USB passthrough setup
- Evidence: docs/internal/subsystems/drivers.md (hardware support matrix: printer/scanner rows)
- Depends on: TASK-09 (USB driver validation), TASK-15 (driver framework)

## Objective

Bring one real USB printer/scanner device (the EPSON L3210 on the development
host) under Shakilla: pass it through to the QEMU guest, enumerate it with the
guest USB stack, implement the printer class driver, and evaluate the scanner
protocol. Support is only claimed for operations proven with the physical
device.

## Current baseline and gap

- The EPSON L3210 (`USB 04B8:1188`, composite) works on the Windows host with
  vendor drivers. Host drivers are not usable by Shakilla.
- The guest USB stack is UHCI-only (USB 1.1) with HID and UVC support; there is
  no printer or scanner class driver and no spooler.
- USB passthrough is not configured: `usbipd-win` is not installed on the host
  and the `usbip` userspace tool is not installed in WSL. The WSL kernel does
  ship `vhci-hcd`, `usbip-core` and `usbip-host` modules.
- QEMU has no emulated USB printer, so an emulator-only test is not possible.

## Scope

### Environment (requires administrator action on the host)

- Install `usbipd-win`, bind the EPSON device and attach it to WSL
  (`usbipd bind --busid ...`, `usbipd attach --wsl --busid ...`).
- Install the `usbip` client tool in WSL and load `vhci-hcd`.
- Add a QEMU `usb-host` device to the xtask runner paths, gated by an explicit
  opt-in flag so normal tests are unaffected.
- Accept that attaching detaches the printer from Windows while the guest owns
  it; restore it after the test.

Recorded 2026-12-23 on the development host:

- `usbipd-win` 5.3.0 installed; EPSON L3210 is `BUSID 1-5`, `04b8:1188`.
- Device attached to WSL; `usbip port` reports
  `Port 00: <Port in Use> at Full Speed(12Mbps)`, so UHCI (USB 1.1) is not a
  speed blocker.
- `linux-tools-virtual` provides the real binary under
  `/usr/lib/linux-tools/<ver>/usbip`; the `/usr/bin/usbip` wrapper refuses the
  Microsoft WSL kernel, so `/usr/local/bin/usbip` symlinks to the real binary.
- xtask opt-in: `SHAKILLA_USB_HOST=vendorid=0x04b8,productid=0x1188` adds
  `-device usb-host,bus=uhci.0,...` to the test VM (unset by default).
- First passthrough test (2026-12-23): QEMU attached the device and the guest
  enumerated a second full-speed USB device, but read `0409:55aa` instead of
  `04b8:1188`. Real-device identity is therefore **not** verified yet; the
  guest descriptor path for a composite device needs investigation before
  claiming enumeration.

### Guest USB stack

- Generalize enumeration beyond HID/UVC: interface classes, bulk endpoints,
  configuration selection, class-specific descriptors.
- UHCI is USB 1.1: confirm whether the device enumerates at full speed. If it
  is high-speed only, xHCI (separate milestone) becomes a prerequisite.

### Printer (USB class 7)

- Control requests: GET_DEVICE_ID (IEEE 1284 string), GET_PORT_STATUS,
  SOFT_RESET.
- Bulk OUT data path and a minimal spooler API for a print job.
- A documented, testable output: print a fixed test page (text or ESC/P
  raster) and verify the physical output.

### Scanner (evaluated separately)

- Determine the device's scanner interface (vendor-specific protocol, not
  necessarily USB class 2). The EPSON protocol is undocumented; compare with
  the reverse-engineered SANE `epson2` backend before committing.
- If the protocol cannot be reimplemented safely, record a documented blocker
  and keep the scanner Unsupported.

## Checklist

- [ ] Obtain administrator approval and set up USB passthrough (`usbipd-win`, `usbip`, `vhci-hcd`).
- [ ] Add an opt-in `usb-host` QEMU device to the xtask runners.
- [ ] Enumerate the physical device in the guest and record its descriptors.
- [ ] Generalize the USB stack for non-HID class interfaces and bulk endpoints.
- [ ] Implement the printer class driver and a spooler entry point.
- [ ] Print a fixed test page and verify the physical output.
- [ ] Evaluate the scanner protocol and either implement a minimal capture or record the blocker.
- [ ] Update the hardware support matrix with the physical-device evidence.

## Acceptance criteria

- The device is enumerated by the guest USB stack with recorded descriptors.
- A print job reaches the printer and produces the expected physical page.
- The scanner row states either a working capture or a documented blocker with the protocol evidence.
- Normal QEMU tests stay unchanged and green when passthrough is not enabled.

## Out of scope

- Reusing Windows host drivers or vendor binaries.
- Universal support for every printer/scanner.
- Print/scan over network protocols.
