# TASK-42 — Process Manager & Service Control UI

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-06 (process lifecycle), TASK-08 (input), TASK-39 (hardware monitoring), TASK-33 (system preferences)

## Objective

Define and implement Shakilla's process manager and service control UI — real-time process viewer with resource usage, service enable/disable, startup management, and process tree visualization. No claim of process management parity until executable evidence demonstrates core features.

## Scope

- Real-time process list with CPU, memory, and I/O usage
- Process tree visualization with parent-child relationships
- Process termination and suspension controls
- Service status display with enable/disable options
- Startup program management with auto-start control
- Process priority adjustment (nice/renice equivalent)
- Service dependency visualization
- Scheduled task/task scheduler integration
- Integration with Windows-compatible APIs for process enumeration
- Search and filter functionality for processes/services

## Checklist

- [ ] Design the process manager UI architecture
- [ ] Design service management interface
- [ ] Implement real-time process monitoring
- [ ] Implement process tree visualization
- [ ] Implement process termination controls
- [ ] Implement service enable/disable functionality
- [ ] Implement startup program management
- [ ] Build process manager UI as PE executable
- [ ] Test process monitoring in QEMU environment
- [ ] Test service control functionality
- [ ] Test startup program management
- [ ] Run process manager tests with PROCESS_MGR_OK markers
- [ ] Update API reference with process management documentation

## Acceptance criteria

The process manager UI displays running processes with resource usage, allows service control and startup management, and provides actionable insights. No claim of "process manager" is made until working executables demonstrate the features.

## Out of scope

Real-time profiling tools, memory dump analysis, crash dump handling, and general "process manager" claims without working executables.