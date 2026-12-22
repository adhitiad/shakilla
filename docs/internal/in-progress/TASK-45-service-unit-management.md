# TASK-45 — Service Unit Management

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-06 (process lifecycle), TASK-42 (process manager), TASK-33 (system preferences)

## Objective

Define and implement Shakilla's service unit management — declarative service definitions, dependency management, startup/shutdown orchestration, and service status display. No claim of systemd parity until executable evidence demonstrates core features.

## Scope

- Service/unit file format (similar to systemd .service files)
- Service dependency management with ordering
- Service states: enabled, disabled, active, inactive, failed
- Service autostart configuration across boot levels
- Service logging integration
- Service template instances (nginx@.service equivalent)
- Service resource limits (CPU, memory, file descriptors)
- Service sandboxing (if security permits)
- Integration with Windows-compatible service APIs
- CLI service command (service enable/disable/start/stop/status)
- GUI service manager with tree view

## Checklist

- [ ] Design the service unit file format
- [ ] Design service dependency graph
- [ ] Implement service state machine
- [ ] Implement dependency resolution algorithm
- [ ] Implement service enable/disable logic
- [ ] Implement autostart configuration
- [ ] Build service manager UI as PE executable
- [ ] Test service startup/shutdown in QEMU
- [ ] Test dependency ordering between services
- [ ] Run service tests with SERVICE_MGMT_OK markers
- [ ] Update API reference with service documentation

## Acceptance criteria

The service manager can define, enable/disable, and monitor services with proper dependency ordering. No claim of "service management" is made until working executables demonstrate the features.

## Out of scope

Full systemd compatibility, socket activation, D-Bus service activation, service sandboxing beyond basic permissions, and general "service management" claims without working executables.