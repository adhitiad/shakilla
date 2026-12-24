# PCI Enumeration and Interrupt Routing

## Overview

This document describes the PCI firmware discovery mechanism and interrupt routing model implemented in Shakilla.

## Discovery Process

### Boot Sequence

1. **PCI Initialization** (`arch::pci::pci_init`): Runs during boot after:
   - IDT setup and PIC initialization
   - PIT programming
   - Before heap initialization (uses stack-based allocation)

2. **Configuration Space Access** (PCI Configuration Mechanism #1):
   - **CONFIG_ADDR port**: 0xCF8 (32-bit write)
   - **CONFIG_DATA port**: 0xCFC (32-bit read/write)
   - Address encoding: `0x80000000 | (bus << 16) | (device << 11) | (function << 8) | (offset & 0xFC)`

3. **Enumeration**:
   - Scans bus 0..255, device 0..31, function 0..7
   - Device present when vendor ID != 0xFFFF
   - Multifunction devices: header bit `HEADER_TYPE_MULTIFUNC` (0x80)

### Discovered Information

Each PCI function yields:
- **Vendor ID / Device ID**: Unique device identifier (e.g., 0x8086/0x1237 for QEMU default CPU)
- **Class / Subclass / Prog IF**: Device classification (MassStorage/01/00 = AHCI controller)
- **Base Address Registers (BARs)**: MMIO and I/O port ranges with decoded sizes
- **Interrupt pin**: 0=none, 1=INTA, 2=INTB, 3=INTC, 4=INTD
- **Interrupt line**: Legacy IRQ assignment (0xFF = unassigned)

## BAR Decoding Algorithm

1. Read current BAR value (raw)
2. Disable I/O and memory decoding in command register
3. Write all ones to BAR
4. Read back to get size mask
5. Restore original value and command
6. Calculate length: `(!mask).wrapping_add(1)`

For 64-bit BARs:
- Lower 32 bits form first BAR
- Upper 32 bits form second BAR
- Combined to form 64-bit base address

## Interrupt Routing Model

### Legacy INTx# Routing

```
PCI Interrupt Pin → Firmware-Programmed Interrupt Line (IRQ)
INTA# → IRQ 11
INTB# → IRQ 10
INTC# → IRQ 9
INTD# → IRQ 3 (convention varies)
```

Firmware assigns interrupt lines via:
- ACPI tables (MADT, DSDT)
- Default PIC routing (IRQ 11 for INTA# is common QEMU default)

### MSI and MSI-X Support

Devices may advertise MSI/MSI-X capability in configuration space:

**MSI Capability** (offset 0x05):
- Control field offset +2:
  - Bits 0-2: MMC (MSI messages control) - number of vectors = 1 << MMC
  - Bit 7: 64-bit addressing support
  - Bit 8: Per-vector masking support

**MSI-X Capability** (offset 0x11):
- Control field offset +2:
  - Bits 0-10: ENABLE, VTC (vectors = control & 0x7FF) + 1
  - Table BAR: bits 3-5 select BAR
  - Table offset: bits 0-31 give offset within BAR
  - PEMA (pending edge array) BAR: bits 4-6 select BAR
  - PEMA offset: bits 0-31 give offset within BAR

### Vector Allocation Priority

1. **MSI-X first**: If device supports MSI-X with multiple vectors, prefer MSI-X
2. **MSI second**: Fall back to MSI with single or multiple vectors
3. **Legacy INTx# last**: Use only if MSI/MSI-X not supported

### LAPIC Integration

MSI/MSI-X vectors are mapped to LAPIC (Local APIC) vectors:
- Vector 0x20-0xFF available for device interrupts
- LVT (Local Vector Table) entries created per device/IRQ

## Implemented Drivers

| Driver | Device ID | Bus | Features |
| --- | --- | --- | --- |
| VGA text | 0x1234:0x1111 | PCI | Firmware-owned mode, pixel access via framebuffer |
| UHCI (USB 1.1) | 0x8086:0x7020 | PCI + I/O | Full device enumeration, HID keyboard/mouse |
| virtio-blk | 0x1af4:0x1001 | PCI | Detached via separate task (TASK-15) |

## Known Limitations

1. **Single CPU only**: SMP interrupt handling (APIC startup) deferred to TASK-13
2. **No MSI-X vector allocation**: Capability discovery only; actual IRQ routing not yet implemented
3. **ACPI table parsing**: Not yet implemented; interrupt routing relies on firmware defaults
4. **PCI bridges**: Not enumerated; only root bus (bus 0) devices are discovered

## References

- PCI Local Bus Specification 3.0+
- Intel Architecture Software Developer's Manual, Volume 3 (Chapter 6: Interrupt Controller)
- ACPI Specification 6.4+ (MADT table for APIC routing)