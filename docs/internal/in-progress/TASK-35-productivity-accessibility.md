# TASK-35 — Productivity Features & Accessibility UI

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-23 (GUI), TASK-26 (shell), TASK-27 (desktop), TASK-08 (input)

## Objective

Define and implement Shakilla's productivity features and accessibility UI — hotkeys, notifications, dictation, screen zoom, keyboard modifiers, calendar widget, and accessibility tools. No claim of "productivity features" parity until executable evidence demonstrates core features.

## Scope

- Global hotkeys system with user-definable key combinations
- Notification center with banner alerts and notification list
- Keyboard accessibility features: Sticky Keys, Slow Keys, Mouse Keys
- Screen zoom and magnification tools
- Dictation system with voice-to-text capability
- Hot Corners implementation (screen corner triggers)
- Clipboard history with visual access
- Calendar widget with date picker and events
- Focus management for accessibility
- Basic voice control commands
- Integration with shell and desktop environment

## Checklist

- [ ] Design the hotkeys architecture with system-wide registration
- [ ] Design the notification center UI with banner system
- [ ] Design calendar widget with date picker and events
- [ ] Implement global hotkey registration and handling
- [ ] Implement notification center with settings
- [ ] Implement Sticky Keys, Slow Keys, Mouse Keys accessibility
- [ ] Implement screen zoom and magnification tools
- [ ] Implement clipboard history with UI access
- [ ] Implement calendar widget with date/time display
- [ ] Build the productivity suite as PE executables
- [ ] Test hotkeys in QEMU environment
- [ ] Test notifications with proper timing and persistence
- [ ] Test accessibility features work correctly
- [ ] Test calendar widget displays correctly
- [ ] Run productivity tests with PRODUCTIVITY_OK markers
- [ ] Update API reference with productivity documentation

## Acceptance criteria

The hotkeys system works globally, notifications display and persist, accessibility tools function correctly, calendar widget displays date/time, and all features integrate with the shell and desktop. No claim of "productivity features" is made until working executables demonstrate the features.

## Out of scope

Full dictation accuracy, live translation, gesture recognition, eye-tracking, predictive text, smart notifications, calendar sync (cloud services), and general "productivity suite" claims without working executables.