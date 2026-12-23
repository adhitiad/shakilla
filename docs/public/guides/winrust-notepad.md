# Shakilla WinRust Notepad / TXT Editor Guide

**Status:** Planned — not implemented. No WinRust binary or Notepad integration exists yet.

## Scope

WinRust is registered as a default-app candidate with the role **Shell + Notepad/TXT editor**. It provides plain text (`.txt`) file creation, viewing, and editing as a Notepad equivalent.

## WinRust role (TASK-22)

| App | Source URL | Version | Role | Optional install | Uninstallable | Desktop icon | Auto-update |
|-----|-----------|---------|------|------------------|---------------|--------------|-------------|
| WinRust | https://github.com/HuhDept/WinRust | Latest | Shell + Notepad/TXT editor | ✅ Yes | ✅ Yes | ✅ Yes | ✅ User-toggle |

## Notepad/TXT editor features (TASK-22g)

- Plain text `.txt` file creation.
- Plain text `.txt` file viewing.
- Plain text `.txt` file editing.
- Registered as the default `.txt` file handler.

## Default-app contract (TASK-22)

- All default apps are **optional during OS installation** — the user can deselect WinRust.
- WinRust is **uninstallable after installation**.
- Auto-update is **user-toggleable** through System Preferences (TASK-33).
- Desktop icon is created during installation only if the user selects WinRust.
- No default app may be described as running or shipping until it reaches Executed (or Conformance-tested) in the application compatibility workload register.

## What is NOT implemented

- No WinRust binary has been downloaded, inspected, or integrated.
- No Notepad/TXT editor executable exists.
- No `.txt` file association exists.
- No desktop icon mechanism exists.

See `TASK-22` and `TASK-22g` in `docs/internal/in-progress/` for the full task specifications.
