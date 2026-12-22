# TASK-26 — Interactive Shell & Terminal Emulator

- Priority: P1
- Status: Not started
- Audit: —
- Depends on: TASK-06 (process lifecycle), TASK-07 (filesystem), TASK-23 (windowing/GUI), TASK-25 (Windows compatibility surface gaps: mutexes, timers, events, TLS)

## Objective

Define and implement Shakilla's interactive shell and terminal emulator — a command-line interface that users can interact with, with command history, tab completion, and basic navigation. The shell must integrate with the PE subsystem and Windows compatibility layer, never claiming general Windows command shell parity without executable evidence.

## Scope

- A shell process that runs in ring 3 as a PE executable
- Line editing with history (up/down arrows), cursor movement, backspace/delete
- Tab completion for executables, DLLs and environment variables
- Environment variable support (`$VAR` syntax like Windows)
- Basic commands: `dir`, `cd`, `type`, `copy`, `move`, `del`, `mkdir`, `rmdir`, `cls`, `exit`
- Command chaining with `&&` and `||`
- Pipes: `command1 | command2` with proper handle inheritance
- Integration with Windows-compatible APIs: CreateProcess, WaitForSingleObject, ReadFile/WriteFile
- Terminal emulator with scrollback buffer and proper keyboard input handling
- Unicode support for filenames and output
- No bash/zsh-style features that Windows users expect differently

## Checklist

- [ ] Design the shell command model with Windows-compatible syntax and behavior (not bash)
- [ ] Implement line editor with history and cursor movement
- [ ] Implement tab completion for executables and environment variables
- [ ] Implement basic commands: `dir` (equivalent to `ls`), `cd`, `type` (equivalent to `cat`), `copy`, `move`, `del`, `mkdir`, `rmdir`, `cls`, `exit`
- [ ] Implement command chaining (`&&`, `||`) and pipes
- [ ] Test terminal keyboard input handling (Arrow keys, home/end, etc.)
- [ ] Build the shell as a PE executable and verify it loads in QEMU
- [ ] Run shell commands and verify output markers (SHELL_OK, PIPE_OK, EXIT_OK)
- [ ] Update API reference with shell command documentation
- [ ] Update architecture overview with shell process diagram

## Acceptance criteria

The shell runs as a PE executable, implements basic Windows-style commands, pipes and history work correctly, and QEMU tests show all markers. No claim of "shell" support is made until a working executable demonstrates the features.

## Out of scope

PowerShell compatibility, extensive scripting language features, bash-style features (wildcards, braced expansion), advanced job control, shell scripts as first-class executables (batch files deferred to later), and general "command-line shell" claims without working executables.