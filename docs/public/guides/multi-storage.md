# Shakilla Multi-Storage Guide (NVMe + SATA)

**Status:** Planned — not implemented. No kernel or bootloader code exists yet.

## Scope

Shakilla plans to support multiple storage devices, with the default configuration being **one M.2 NVMe SSD + one M.2 SATA/AHCI SSD**. Each device is handled by its own independent driver.

## Device drivers (TASK-15)

| Device | Interface | Form factor | Driver | Queue model |
|--------|-----------|-------------|--------|-------------|
| M.2 NVMe | NVMe over PCIe | M.2 | NVMe driver | Submission/completion queue pairs (QID-based) |
| M.2 SATA | AHCI over SATA | M.2 | AHCI/SATA driver | Command list ordering |

- Each storage controller is detected and enumerated independently via PCI configuration space.
- Per-device IRQ/MSI-X vectors, DMA buffers, and queue pairs are maintained separately.
- Requests from different controllers are **not merged** unless a driver explicitly supports cross-device merge with correct completion tracking and ordering.
- Per-device queue depth limits, timeout and cancellation are applied independently.

## Boot-device selection (TASK-15 / TASK-18 / TASK-28)

When two storage devices are present, the **bootloader menu (UEFI/BIOS)** enumerates all detected storage devices and lets the user choose the boot target. The non-selected device remains available for user data.

## Partition policy (mandatory, TASK-28)

| Condition | Rule |
|-----------|------|
| Single storage device | Exactly **one partition** spanning the usable disk area. The build/installer must **refuse**, not silently add, a second partition. |
| Two storage devices | **One partition per device** (NVMe and SATA/AHCI separate, never spanned). The non-selected device keeps its own one-partition layout. |

## What is NOT implemented

- No NVMe driver code exists in `kernel/src/drivers/`.
- No AHCI/SATA driver code exists in `kernel/src/drivers/`.
- No bootloader boot-device menu exists.
- No partition creation or enforcement exists in `xtask`.

See `TASK-15`, `TASK-18` and `TASK-28` in `docs/internal/in-progress/` for the full task specifications.
