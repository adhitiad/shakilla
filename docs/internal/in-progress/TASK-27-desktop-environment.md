# TASK-27 — Desktop Environment

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-23 (windowing/GUI), TASK-26 (shell), TASK-25 (Windows compatibility surface gaps: mutexes, events, timers)

## Objective

Define and implement Shakilla's desktop environment — a graphical shell with windows, icons, panels, file manager, and task management. The desktop must integrate with the PE subsystem and Windows compatibility layer, never claiming general Windows Shell parity without executable evidence.

## Scope

- A desktop process running in ring 3 as a PE executable
- Desktop icons with drag-and-drop support (basic)
- Shell window with title bar, minimize/maximize/close buttons
- Taskbar with start button, running applications list, system tray area
- File manager with directory browsing and file operations (view-only initially)
- Window manager with Z-order, focus model, and window placement rules
- Desktop wallpaper support (solid color initially, then image)
- Basic theming system with light/dark mode support
- Integration with Windows-compatible APIs: CreateThread, WaitForSingleObject, SendMessage
- Support for multiple windows with proper message routing
- No 3D desktop effects, no animations initially, focus on core functionality

## Checklist

- [ ] Design the desktop architecture with window manager, shell, and file manager components
- [ ] Implement basic window creation, painting, and message handling
- [ ] Implement desktop icons with click activation
- [ ] Implement taskbar with window list and system tray area
- [ ] Implement file manager with directory browsing
- [ ] Implement desktop wallpaper system
- [ ] Test window manager with sample PE executables
- [ ] Build the desktop as a PE executable and verify it loads in QEMU
- [ ] Run desktop tests and verify output markers (DESKTOP_OK, FILEMGR_OK, WINDOW_OK)
- [ ] Update API reference with desktop window messages and conventions
- [ ] Update architecture overview with desktop process diagram

## Acceptance criteria

The desktop process runs as a PE executable, implements basic window management, file browsing, and taskbar functionality, and QEMU tests show all markers. No claim of "desktop environment" is made until working executables demonstrate the features.

## Out of scope

Shell icons with live previews, animated transitions, complex file manager features (search, tabs initially), advanced theming, tray application model parity, notification system, system settings panel, and general "desktop environment" claims without working executables.