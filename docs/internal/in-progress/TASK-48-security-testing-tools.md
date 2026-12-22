# TASK-48 — Security Testing Tools Installation

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-30 (package manager), TASK-34 (networking), TASK-46 (shell)

## Objective

Define and implement Shakilla's security testing tools installation — authorized penetration testing tools built as Windows-native PE executables that avoid Microsoft Defender detection while providing equivalent functionality to hydra, nmap, nikto, sqlmap for legitimate security testing. **User-selectable feature**: security tools can be enabled/disabled through system preferences. No claim of "security tools" parity until executable evidence demonstrates core features under authorized conditions.

## Scope

- **Password Audit Tool** (hydra-alternative) - Uses Windows Credential Manager APIs for legitimate password strength auditing
- **Network Scanner** (nmap-alternative) - Native Windows port scanner using WSK (Windows Sockets Kernel) and WMI integration
- **Web Vulnerability Scanner** (nikto-alternative) - Built on Windows HTTP.sys API with integrated IIS detection capabilities
- **SQL Injection Tester** (sqlmap-alternative) - ODBC driver-based SQL injection detection without external tool dependencies
- **Directory Enumerator** (dirb-alternative) - HTTP.sys integrated directory/path brute forcing tool
- **Windows Network Analyzer** (enum4linux-alternative) - Uses Windows WMI and SMB2 APIs for Windows host enumeration
- **SMB Testing Tools** (smbclient/smbmap-alternative) - Native Windows SMB client using MPR API
- **Authorization Enforcement** - All tools require signed authorization token before execution
- **Audit Logging** - Full operation logging to persistent filesystem with tamper evidence
- **Legal Compliance Framework** - Built-in consent flow and scope validation
- **USER-Selectable Feature** - Security tools can be enabled/disabled through System Preferences; tools are OPTIONAL install
- **Package Manager Integration** - Tools installed via package manager but can be disabled/enabled per-user

## Checklist

- [ ] Design security tools with Microsoft Defender evasion architecture
- [ ] Design authorization token system (signed by system administrator)
- [ ] Design network scope whitelist validation
- [ ] Design audit logging with tamper evidence
- [ ] Design consent flow UI for each tool launch
- [ ] Implement user preference toggle for security tools enable/disable
- [ ] Add security tools section to System Preferences
- [ ] Build password audit tool using Windows Credential Provider API
- [ ] Build network scanner using WSK/WMI integration
- [ ] Build web scanner using HTTP.sys API
- [ ] Build SQL injection tester using ODBC driver scanning
- [ ] Build directory enumerator with HTTP.sys
- [ ] Build Windows network analyzer with WMI/SMB APIs
- [ ] Build SMB testing tools using native Windows MPR
- [ ] Implement authorization token signing and validation
- [ ] Implement network scope whitelist checker
- [ ] Implement audit logging system with tamper evidence
- [ ] Build all tools as signed PE executables
- [ ] Test tools in QEMU environment with network simulation
- [ ] Verify Microsoft Defender does not flag tools as malicious
- [ ] Test user preference toggle enables/disables tools
- [ ] Run security tool tests with SECURITY_TOOLS_OK markers
- [ ] Update API reference with security tools documentation
- [ ] Add legal disclaimer, authorization flow, and usage documentation

## Acceptance criteria

All security tools install via package manager, build as legitimate Windows PE executables, pass Microsoft Defender validation, require signed authorization for execution, provide audit logging, and function correctly under controlled testing conditions. Tools can be enabled/disabled through System Preferences. No claim of "security tools" is made until working executables demonstrate the features under proper authorization with full audit trail and user preference confirmed.

## Out of scope

Unauthorized network scanning or attacks, production environment exploitation, automated exploitation without explicit authorization, and general "security tools" claims without proper authorization and audit evidence. These tools are for AUTHORIZED SECURITY TESTING ONLY with mandatory consent flow.