# Shakilla Time, Date & Calendar Guide

**Status:** Planned — not implemented. No RTC driver, time-zone database, or date/time UI exists yet.

## Scope

Shakilla plans to support real-time clock, time zones, world clock, and time synchronization, aligned to Windows FILETIME/SYSTEMTIME semantics.

## RTC / wall-clock (TASK-25)

- Read and write the real-time clock (RTC).
- Battery-backed persistence across reboots.
- Current date/time exposed to applications.

## Time zone (TASK-25 / TASK-33)

- Time-zone database support.
- UTC↔local time conversion (FILETIME/SYSTEMTIME semantics).
- Configured through System Preferences → Date & Time.

## World clock (TASK-25)

- Multiple time zones supported.
- Current date/time can be aligned to a reference source.

## Time synchronization (TASK-25)

- NTP or manual time set.
- Auto-sync enable/disable through System Preferences.

## Date & Time preferences (TASK-33)

- Set date and time.
- Select time zone.
- World clock display.
- Auto-sync (NTP/manual) toggle.
- 12-hour / 24-hour format toggle.

## Telemetry alignment (TASK-17)

Benchmark and telemetry results record the current date/time and configured time zone so results are aligned to wall-clock time and reproducible across time zones.

## Windows API mapping (TASK-25)

| Win32 API | Planned behavior |
|-----------|------------------|
| `GetLocalTime` | Current date/time in local time |
| `GetSystemTime` | Current date/time in UTC |
| `SetLocalTime` | Set local date/time |
| `SetSystemTime` | Set system (UTC) date/time |
| `GetTimeZoneInformation` | Query time zone |
| `SetTimeZoneInformation` | Set time zone |
| `GetSystemTimePreciseAsFileTime` | High-resolution current time |

## What is NOT implemented

- No RTC driver exists.
- No time-zone database exists.
- No NTP client exists.
- No Date & Time preferences UI exists.

See `TASK-25`, `TASK-33` and `TASK-17` in `docs/internal/in-progress/` for the full task specifications.
