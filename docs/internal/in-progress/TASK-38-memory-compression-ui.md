# TASK-38 — Memory Compression UI

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-17 (performance telemetry), TASK-23 (GUI), TASK-28 (filesystem), TASK-33 (system preferences)

## Objective

Define and implement Shakilla's memory compression UI — a user interface for monitoring, managing, and configuring memory compression features. Windows 11's memory compression runs in the background, but users need visibility into its operation and control over compression behavior.

## Scope

- A memory compression status panel in system preferences
- Real-time memory usage display with compression statistics
- User-toggle for enabling/disabling memory compression
- Configuration options for compression level and aggressiveness
- Integration with Windows-compatible memory APIs (NtSetInformationVirtualMemory, NtQuerySystemInformation)
- Memory pressure indicator with visual feedback
- Compression ratio display and historical trends
- Support for memory compression on swap files/pages

## Checklist

- [ ] Design the memory compression UI architecture
- [ ] Design memory usage visualization (charts, bars, graphs)
- [ ] Implement real-time memory usage monitoring
- [ ] Implement compression statistics display
- [ ] Implement user-toggle for memory compression enable/disable
- [ ] Implement compression level configuration
- [ ] Build the memory compression UI as PE executable
- [ ] Test memory compression UI in QEMU with simulated pressure
- [ ] Verify settings persist across reboots
- [ ] Run memory tests with MEMORY_COMPRESSION_OK markers
- [ ] Update API reference with memory management documentation

## Acceptance criteria

The memory compression UI displays real-time statistics, allows user configuration, integrates with performance telemetry, and provides actionable insights. No claim of "memory management UI" is made until working executables demonstrate the features.

## Out of scope

Real-time memory compression engine (kernel-level), automatic compression scheduling, memory compression for hibernation files, and general "advanced memory management" claims without working executables.