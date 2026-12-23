# Shakilla Monitoring & Control Guide

**Status:** Planned — not implemented. No dashboard, telemetry consumer, or monitoring executable exists yet.

## Scope

Shakilla plans to provide a unified logging and monitoring dashboard with hardware health, performance metrics, security health, and user controls.

## Hardware monitoring (TASK-39)

- Real-time CPU usage with per-core breakdown.
- Real-time GPU usage, temperature, and voltage.
- Fan speed monitoring (RPM) with user-controlled fan curves.
- Temperature monitoring for CPU, GPU, and system components.
- Memory usage details with compression statistics.
- Disk I/O activity monitoring.
- Network bandwidth visualization.
- Historical data logging and graphs.
- Integration with Windows-compatible hardware APIs (`NtQuerySystemInformation`, WMI-like structures).
- Support for multiple temperature/fan sensors.

## Security health monitoring (TASK-39 / TASK-43)

- Antivirus/antimalware status.
- Firewall status.
- Security patch level.
- Integrity measurement status.
- Chassis intrusion detection.
- TPM presence and status.
- Secure boot status.
- Unexpected hardware removal alerts.

## Performance control (TASK-39 / TASK-43)

- User-selectable performance modes: Balanced, High Performance, Eco mode.
- Mode selection tied to scheduler and power-management primitives.

## Health control (TASK-43)

- Manual health scan trigger.
- Health report generation.
- Health alert thresholds.

## Logging dashboard (TASK-43)

- Unified system log viewer with filtering and search.
- Performance metrics dashboard with live graphs.
- Log export (CSV, JSON formats).
- Log retention and rotation policies.
- Real-time log streaming with timestamp filtering.

## What is NOT implemented

- No monitoring dashboard executable exists.
- No telemetry consumer exists in the kernel.
- No hardware sensor driver integration exists.
- No log export or retention exists.

See `TASK-39`, `TASK-43` and `TASK-17` in `docs/internal/in-progress/` for the full task specifications.
