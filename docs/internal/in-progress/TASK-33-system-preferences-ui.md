# TASK-33 — System Preferences & Control Panel

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-27 (desktop), TASK-28 (writable filesystem), TASK-31 (installer)

## Objective

Define and implement Shakilla's system preferences and control panel — a centralized UI for configuring system-wide settings, user preferences, and application controls. No claim of "System Preferences" parity until executable evidence demonstrates core features.

## Scope

- A system preferences application that runs as a PE executable
- Categories: General, Appearance, Applications, Users & Groups (basic), Security, Network, Hardware, Date & Time
- Preference storage in writable filesystem (not registry)
- Integration with Windows-compatible APIs for settings persistence
- Dark/Light mode toggle capability
- Basic accessibility settings (keyboard shortcuts, zoom, voice control toggle)
- Application launch defaults configuration
- No claims of full System Preferences coverage until all categories are implemented and tested

## Checklist

- [ ] Design the preferences architecture and data model
- [ ] Design the preferences UI with category navigation
- [ ] Implement General preferences (about, updates, startup)
- [ ] Implement Appearance preferences (themes, colors, wallpaper)
- [ ] Implement Applications preferences (default apps, extensions)
- [ ] Implement basic Users & Groups (user accounts, groups)
- [ ] Implement Security preferences (updates, privacy indicators, security tools toggle)
- [ ] Implement security tools enable/disable toggle in preferences
- [ ] Implement Network preferences (basic connection status)
- [ ] Implement Hardware preferences (display, audio, input devices)
- [ ] Implement Date & Time preferences (set date/time, time zone, world clock, auto-sync NTP/manual, 12/24-hour format)
- [ ] Build the preferences app as a PE executable
- [ ] Test preferences application in QEMU
- [ ] Verify settings persist across reboots
- [ ] Run preferences tests with PREFERENCES_OK markers
- [ ] Update API reference with preferences documentation

## Acceptance criteria

The preferences application runs, displays categories (including Date & Time), saves and loads settings from the writable filesystem, and persists across reboots. Date & Time settings (time zone, world clock, sync mode) are saved and applied. No claim of "System Preferences" is made until working executables demonstrate the features.

## Out of scope

Full System Preferences parity, iCloud integration, parental controls, diagnostic tools, firmware updates, remote management, and general "control panel" claims without working executables.