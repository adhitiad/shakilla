# TASK-47 — Killa Terminal (Default Terminal Application)

- Priority: P2
- Status: Not started
- Audit: —
- Depends on: TASK-26 (shell), TASK-46 (shell ecosystem), TASK-08 (input), TASK-23 (GUI)

## Objective

Define and implement Shakilla's "killa" terminal application — a modern terminal emulator with full command support including rm, cls, and other Unix commands, designed to be the default terminal alongside bash, git, ps, and cmd. No claim of "terminal parity" until executable evidence demonstrates core features.

## Scope

- A graphical terminal emulator application built for Shakilla OS
- Default terminal replacement/supplement to bash, git, ps, cmd
- Full Unix command support: rm, cls, ls, cat, echo, pwd, cd, mkdir, rmdir, cp, mv, grep, find, chmod, chown, etc.
- Tab completion for executables, files, and environment variables
- Command history with navigation (up/down arrows, Ctrl+R)
- Customizable themes and font settings
- Split pane support (vertical and horizontal)
- Session management with saved layouts
- Keyboard shortcuts integration (Ctrl+Shift+T, Ctrl+W, Ctrl+L)
- Scrollback buffer with search functionality
- Transparency and blur effects (if graphics support available)
- Integration with Windows-compatible APIs for terminal operations
- Script execution support with shebang handling

## Checklist

- [ ] Design the killa terminal architecture and UI layout
- [ ] Design command parsing and execution engine
- [ ] Design tab completion system
- [ ] Implement full Unix command support (rm, cls, ls, etc.)
- [ ] Implement shell integration with bash, git, ps, cmd
- [ ] Implement tab completion for files and commands
- [ ] Implement command history with persistence
- [ ] Implement customizable themes and fonts
- [ ] Implement split pane functionality
- [ ] Build killa terminal as PE executable
- [ ] Test terminal commands (rm, cls, ls, etc.) in QEMU
- [ ] Test integration with bash, git, ps, cmd
- [ ] Run terminal tests with KILLA_TERMINAL_OK markers
- [ ] Update API reference with terminal documentation

## Acceptance criteria

The killa terminal runs as a PE executable, supports all planned Unix commands (including rm and cls), integrates with existing shells, provides tab completion and history, and displays all markers in QEMU tests. No claim of "terminal" is made until working executables demonstrate the features.

## Out of scope

Full bash emulation beyond builtins, zsh features, fish features, advanced scripting libraries, TUI applications, and general "terminal" claims without working executables.