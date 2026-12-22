# TASK-22e — Design App Sandbox Architecture

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-22 (default apps contract), TASK-24 (security foundation), TASK-23 (windowing/GUI layer)

## Objective

Design Shakilla's App Sandbox — Windows MSIX/AppContainer equivalent for isolating applications. **No Windows Defender dependency; uses native Shakilla security APIs.** No claim of app sandbox parity until executable evidence demonstrates core features.

## Scope

- Application sandboxing for default apps and user-installed apps
- File system isolation per application (each app sees own virtual root)
- Network access control per application (allow/block/limit)
- Process isolation: each app runs in separate address space
- Capability-based permissions: camera, microphone, location, contacts
- Integration with default-app contract (TASK-22 manifest includes sandbox permissions)
- User can configure sandbox settings per app after installation
- User can disable sandbox per app if needed
- No claim of full app sandbox parity until working executable demonstrates features

## Checklist

- [ ] Design app sandbox architecture for Shakilla OS (no Windows dependency)
- [ ] Design file system isolation per application
- [ ] Design network access control per application
- [ ] Design process isolation mechanism
- [ ] Design capability-based permission model
- [ ] Design integration with default-app manifest (TASK-22)
- [ ] Design sandbox configuration UI in System Preferences (TASK-33)
- [ ] Build app sandbox module for Shakilla
- [ ] Test sandbox isolation in QEMU environment
- [ ] Test sandbox permission configuration
- [ ] Run app sandbox tests with APPSANDBOX_OK markers
- [ ] Update API reference with app sandbox documentation

## Acceptance criteria

App sandbox loads, isolates applications by filesystem/network/process, enforces capability permissions, integrates with default-app manifest, supports per-app configuration, and can be disabled per app. No claim of "app sandbox architecture" is made until working executables demonstrate the features.

## Out of scope

Full MSIX/AppContainer compatibility, advanced sandbox features (clipboard isolation, drag-drop sandboxing, etc.), and general "app sandbox" claims without working executables.