# TASK-34 — Networking & Connectivity UI

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-15 (networking driver), TASK-23 (GUI), TASK-27 (desktop), TASK-28 (filesystem)

## Objective

Define and implement Shakilla's networking and connectivity UI — network status display, Wi-Fi selection, Bluetooth pairing, and connection management interface. No claim of "networking UI" parity until executable evidence demonstrates core features.

## Scope

- A network status menu in the taskbar/dock area
- Wi-Fi network selection and connection UI
- Bluetooth device discovery and pairing interface
- Ethernet connection status display
- VPN connection management (basic)
- Network usage statistics display
- Location services (optional, user-controlled): location on/off toggle, per-app location permission, location provider selection (GPS/Wi-Fi/cell/IP), no location collection unless user explicitly enables
- AirDrop-like file transfer UI between Shakilla devices (future)
- No claims of full networking parity until each feature is independently tested and verified

## Checklist

- [ ] Design the network status UI architecture
- [ ] Design the Wi-Fi selection UI with network list
- [ ] Design the Bluetooth pairing UI with device discovery
- [ ] Implement network status indicators (connected/disconnected)
- [ ] Implement Wi-Fi scan and connect functionality
- [ ] Implement Bluetooth device discovery and pairing
- [ ] Implement basic Ethernet status monitoring
- [ ] Implement simple VPN connection interface
- [ ] Implement location services UI: on/off toggle, per-app location permission, provider selection, location icon in taskbar when active
- [ ] Build the networking UI as a PE executable
- [ ] Test networking UI in QEMU with emulated network
- [ ] Verify network settings persist across reboots
- [ ] Run networking tests with NETWORKING_OK markers
- [ ] Update API reference with networking UI documentation

## Acceptance criteria

The networking UI displays connection status, allows Wi-Fi selection, enables Bluetooth pairing, offers user-controlled location services, integrates with the desktop/taskbar, and persists settings. No claim of "networking UI" is made until working executables demonstrate the features.

## Out of scope

Full AirDrop functionality, iCloud Keychain integration, enterprise network management, remote desktop, cellular modem UI, continuous location tracking without user consent, and general "networking UI" claims without working executables.