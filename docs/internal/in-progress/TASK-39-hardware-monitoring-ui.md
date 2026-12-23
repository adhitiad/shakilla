# TASK-39 — Hardware Monitoring & Control UI

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-15 (driver framework), TASK-23 (GUI), TASK-27 (desktop), TASK-33 (system preferences)

## Objective

Define and implement Shakilla's hardware monitoring and control UI — real-time CPU, GPU, and fan monitoring with user-accessible control settings. Windows 11 provides this in Task Manager Performance tab and separate monitoring apps.

## Scope

- A hardware monitoring panel accessible from system preferences
- Real-time CPU usage graph with core-by-core breakdown
- Real-time GPU usage, temperature, and voltage monitoring
- Fan speed monitoring with RPM display
- Temperature monitoring for CPU, GPU, and system components
- User controls for fan curves and performance modes
- Memory usage details with compression stats
- Disk I/O activity monitoring
- Network bandwidth visualization
- Historical data logging and graphs
- Integration with Windows-compatible hardware APIs (NtQuerySystemInformation, WMI-like structures)
- Support for multiple temperature/fan sensors
- Security-relevant hardware events: chassis intrusion detection, TPM presence/status, secure boot status, unexpected hardware removal alerts

## Checklist

- [ ] Design the hardware monitoring UI architecture
- [ ] Design CPU usage visualization with per-core graphs
- [ ] Design GPU monitoring with temperature/voltage display
- [ ] Design fan speed monitoring with RPM values
- [ ] Design temperature monitoring dashboard
- [ ] Implement CPU usage monitoring and display
- [ ] Implement GPU monitoring interface
- [ ] Implement fan speed monitoring
- [ ] Implement user-controlled fan curves
- [ ] Implement performance mode selector (Balanced, High Performance, Eco mode)
- [ ] Implement temperature-based fan control
- [ ] Build the hardware monitoring UI as PE executable
- [ ] Test CPU monitoring in QEMU with stress tests
- [ ] Test GPU monitoring (simulated/virtual GPU)
- [ ] Test fan speed controls (emulated)
- [ ] Run hardware tests with HARDWARE_MONITOR_OK markers
- [ ] Update API reference with hardware monitoring documentation

## Acceptance criteria

The hardware monitoring UI displays real-time CPU, GPU, and fan information, allows user configuration of fan curves and performance modes, integrates with the desktop environment, and provides actionable insights. No claim of "hardware monitoring UI" is made until working executables demonstrate the features.

## Out of scope

Real-time fan speed hardware control (write to EC registers), overclocking, hardware failure prediction, professional-grade monitoring (like HWiNFO), third-party sensor device support (external USB sensors), and general "hardware monitoring" claims without working executables.