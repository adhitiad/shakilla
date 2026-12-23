# Shakilla Public Guides

This directory contains end-user and operator guides for Shakilla features.

Each guide describes a planned feature area. Guides are marked **Planned — not implemented** until the corresponding kernel, driver, or userland code exists and passes automated tests.

## Guides

| Guide | Feature area | Status |
|-------|-------------|--------|
| [multi-storage.md](multi-storage.md) | NVMe (M.2 NVMe) + AHCI/SATA (M.2 SATA) multi-storage, partition policy, boot-device selection | Planned |
| [power-management.md](power-management.md) | Sleep (tidur), lock (kunci), restart | Planned |
| [monitoring-control.md](monitoring-control.md) | Hardware health, performance, security monitoring and control dashboard | Planned |
| [time-date.md](time-date.md) | RTC, time zone, world clock, date/time preferences | Planned |
| [winrust-notepad.md](winrust-notepad.md) | WinRust Notepad/TXT editor (default `.txt` handler) | Planned |
| [location-services.md](location-services.md) | Optional, user-controlled location services | Planned |

## Documentation convention

All guides in this directory describe **planned** behavior taken from internal task documents (`docs/internal/in-progress/`). Nothing in these guides is claimed as working until:

1. A kernel handler or driver exists.
2. A DLL export or userland executable exists (where applicable).
3. An automated test proves the behavior.
4. The task is moved from `Not started` to `Done` in the internal backlog.

See [the internal roadmap](../internal/roadmap.md) and [the task backlog](../internal/in-progress/README.md) for implementation status.
