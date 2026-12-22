# TASK-36 — Development Tools Integration

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-26 (shell), TASK-27 (desktop), TASK-30 (package manager), TASK-32 (WinRust/RSCode integration)

## Objective

Define and implement Shakilla's development tools integration — terminal with tabs, Git GUI tools, debugging interfaces, build system integration, and language server protocol support. No claim of "development environment" parity until executable evidence demonstrates core features.

## Scope

- Terminal emulator with tabbed interface and split panes
- Git GUI for commit history, branch management, and diff viewer
- Debug adapter protocol integration for Rust/other languages
- Build system (Cargo) integration with UI feedback
- Language server protocol client for IntelliSense
- Package manager integration for crate dependencies
- Project templates and new project wizard
- Integrated terminal within IDE (WinRust/RSCode)
- Build output console with syntax highlighting

## Checklist

- [ ] Design the terminal emulator architecture with tabs
- [ ] Design the Git GUI with history viewer
- [ ] Implement terminal with tabs, panes, and shell integration
- [ ] Implement Git GUI with commit/branch/diff functionality
- [ ] Implement debugger integration (basic)
- [ ] Implement Cargo build system integration
- [ ] Implement LSP client for code completion
- [ ] Build development tools as PE executables
- [ ] Test terminal with shell commands in QEMU
- [ ] Test Git GUI with repository operations
- [ ] Test build integration with sample projects
- [ ] Run development tools tests with DEVTOOLS_OK markers
- [ ] Update API reference with development tools documentation

## Acceptance criteria

The terminal works with tabs, Git GUI can manage repositories, debugger attaches to processes, build integration works correctly, and all tools integrate smoothly. No claim of "development environment" is made until working executables demonstrate the features.

## Out of scope

Full LSP feature set, remote debugging, container integration, CI/CD pipeline tools, mobile development, and general "IDE" claims without working executables.