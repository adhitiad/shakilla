# Shakilla Location Services Guide

**Status:** Planned — not implemented. No location provider, permission system, or location UI exists yet.

## Scope

Shakilla plans to provide optional, user-controlled location services. Location data is **never collected without explicit user consent**.

## Location controls (TASK-34)

- **Location on/off toggle** — user enables or disables location services globally.
- **Per-app location permission** — grant or deny location access for each application.
- **Location provider selection** — GPS / Wi-Fi / cell / IP provider selection.
- **Location icon in taskbar** — shown when location is active.

## Privacy

- No location collection without explicit user consent.
- No continuous location tracking without user consent.
- Location data is not shared with third parties by default.

## What is NOT implemented

- No location provider driver exists.
- No location permission system exists.
- No location UI exists.
- No taskbar location icon exists.

See `TASK-34` in `docs/internal/in-progress/` for the full task specification.
