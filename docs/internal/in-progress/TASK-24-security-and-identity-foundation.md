# TASK-24 — Security and Identity Foundation

- Priority: P1
- Status: Not started
- Audit: —
- Depends on: TASK-05 (syscall boundary), TASK-06 (process lifecycle), TASK-10 (memory invariants), TASK-15 (security-token device classes)

## Objective
Define and build Shakilla's security and identity foundation: an integrity/boot-verification path, kernel hardening beyond the PE/syscall boundary, address-space randomization, and credential/identity management. No claim of general Windows security parity; every statement is bounded by executable evidence.

## Scope
- Secure/measured boot: boot-time integrity measurement over the kernel, initramfs and boot images, with a documented chain, recorded hashes per boot, and a boot-time verification path that fails closed.
- Kernel hardening beyond PE/syscall boundary: attack-surface audit of remaining unchecked paths, randomized user-mode base addresses (or a documented reason randomization is deferred), W^X enforcement aligned with TASK-14, and removal of RWX acceptance.
- Authentication and credential management: an identity model for processes, credential/secret storage, and support for smart-card, biometric and YubiKey-class security-token identity (tied to TASK-15's device classes).
- Workstation lock (kunci/lock): lock screen on Win+L / idle timeout, session lock that requires re-authentication to unlock, and integration with TASK-15's hardware power/reset primitives so lock does not sleep or restart the system.
- Boundary with default apps (TASK-22) and the workload register: security posture per app, never a blanket "secure" claim.
- Shakilla Security Model - no Windows Defender dependency: security tools use native Windows APIs (Credential Provider, WSK, WMI, HTTP.sys, ODBC) for legitimate penetration testing without triggering Windows Defender signatures. All security tools require signed authorization tokens and audit logging.

## Checklist
- [ ] Agree the boot-integrity contract (what is measured, how the chain is verified, fail-closed behavior).
- [ ] Design measured/secure boot with per-boot hashes recorded as evidence.
- [ ] Audit remaining kernel attack surface beyond TASK-04/TASK-05 and close the gaps.
- [ ] Randomize user-mode base addresses or record the deferral rationale.
- [ ] Enforce W^X (no RWX sections) and document the policy.
- [ ] Design the identity/credential model and credential storage.
- [ ] Tie smart-card, biometric and YubiKey-class identity to TASK-15 device classes and test them.
- [ ] Design and implement workstation lock: lock screen, idle-timeout lock, Win+L lock, re-authentication to unlock, no sleep/restart side effects.
- [ ] Define Shakilla Security Model - no Windows Defender dependency (native Windows API tools instead).
- [ ] Implement signed authorization token system for security tools execution.
- [ ] Implement audit logging infrastructure with tamper evidence.
- [ ] Update the API matrix, architecture doc and roadmap with the verified contract.

## Acceptance criteria
The integrity/boot contract is written and bounded; measurements are recorded per boot; randomized user-mode mappings or a documented deferral rationale exists; the identity/credential model is designed; and no security claim is made beyond the tested scope.

## Out of scope
General Windows security parity, TPM-based hardware attestation (separate scope), and full NT-style access control/ACL enforcement unless separately designed.
