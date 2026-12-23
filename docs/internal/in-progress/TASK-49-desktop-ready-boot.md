# TASK-49 — Desktop Ready Boot Optimization

- Priority: P1
- Status: Not started
- Audit: —
- Depends on: TASK-23 (windowing/GUI), TASK-27 (desktop environment), TASK-28 (writable filesystem), TASK-29 (graphics driver)

## Objective

Define and implement Shakilla's desktop-ready boot optimization — boot from power-on to usable desktop in **3-6 seconds**, faster than Windows (15-30 seconds) and Linux (5-10 seconds). No claim of desktop-readiness until executable evidence demonstrates boot time under QEMU and physical hardware.

## Scope

- Boot time measurement from BIOS/UEFI handoff to first desktop frame displayed
- Critical path analysis: bootloader → kernel → initramfs → window manager → desktop shell
- Parallel initialization of independent subsystems (filesystem, network, input, graphics)
- Minimal initramfs contents: only what's needed for first boot
- Kernel command-line optimization: disable unused drivers, features, and probes
- Framebuffer early console for visual feedback during boot
- Desktop shell pre-loading: WinRust taskbar, start menu, file explorer ready at first frame
- No splash screen delays, no unnecessary waits, no blocking synchronous operations in boot path
- Boot time recorded per boot with timestamp and hash for evidence
- Support for both BIOS and UEFI firmware paths
- Integration with TASK-24 secure boot (measured boot must not add significant delay)
- Restart path (restart): fast reboot from user request back to first desktop frame; flush dirty pages before reboot, skip non-critical probes on warm boot, and measure restart time separately from cold boot.

## Checklist

- [ ] Design the desktop-ready boot path architecture
- [ ] Define boot time measurement points (BIOS handoff, kernel ready, initramfs loaded, window manager ready, desktop shell ready, first frame)
- [ ] Optimize bootloader: minimal stages, fast memory map, direct kernel load
- [ ] Optimize kernel init: parallel device probing, deferred non-critical drivers
- [ ] Optimize initramfs: minimal file set, fast extraction
- [ ] Optimize window manager: early framebuffer setup, deferred compositing
- [ ] Optimize desktop shell: pre-loaded icons, taskbar, start menu at first frame
- [ ] Implement boot time telemetry with timestamps and per-boot hashes
- [ ] Test boot time in QEMU (BIOS and UEFI)
- [ ] Test boot time on physical hardware if available
- [ ] Verify desktop is usable (mouse, keyboard, taskbar responsive) within target time
- [ ] Run boot tests with DESKTOP_READY_OK markers
- [ ] Run restart tests: warm reboot returns to usable desktop, dirty pages flushed before reboot, restart time recorded separately from cold boot
- [ ] Update API reference with boot time documentation
- [ ] Update roadmap with desktop-ready performance target

## Acceptance criteria

Desktop environment (WinRust taskbar + start menu + file explorer) is usable within 3-6 seconds from power-on in QEMU, with boot time telemetry recorded. No claim of "desktop ready" is made until working executables demonstrate the boot time under test conditions.

## Out of scope

Splash screen animations, boot themes, multi-language boot menus, hibernation/resume (S4 disk sleep — separate scope from S3 sleep/tidur owned by TASK-15), fast user switching, and general "fast boot" claims without working executables demonstrating 3-6 second boot.

## Performance Targets

| Metric | Windows | Linux | Shakilla Target |
|--------|---------|-------|-----------------|
| Power-on to desktop | 15-30s | 5-10s | **3-6s** |
| Kernel ready | 5-10s | 2-4s | **1-2s** |
| First frame | 10-20s | 3-5s | **2-3s** |
| Usable desktop | 15-30s | 5-10s | **3-6s** |