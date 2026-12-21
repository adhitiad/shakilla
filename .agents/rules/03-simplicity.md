# Rule 03 — Simple, readable, still fully capable

## Principle

Write code that a new contributor can read top-to-bottom and understand without a
debugger. Simple does **not** mean fewer features, weaker validation or shortcuts in
the ABI. The system keeps every capability; only accidental complexity is removed.

## Practices

- Prefer explicit code over clever abstractions and macro tricks. Macros are fine
  for removing repetition (syscall stubs, interrupt stubs) but must expand to
  obvious code.
- One module, one responsibility. If a function needs a paragraph to explain its
  control flow, split it.
- Use early returns and small helper functions; avoid deep nesting.
- Prefer plain data structures (`struct` + free functions) before trait objects or
  generic frameworks. Add a dependency only when it clearly pays for itself and
  record why in `docs/public/architecture-overview.md`.
- Name things after Windows/x86 concepts when they mirror them (`Peb`, `Teb`,
  `IoStatusBlock`, `NtWriteFile`), so documentation and real Windows knowledge apply.
- The kernel is `no_std`: no panics for recoverable conditions. Return `Result` or
  `Option`; `unwrap`/`expect` are forbidden in kernel and compatibility code and are
  rejected by `xtask lint` and clippy. Boot-time failure goes through `init_failed`.
  User-mode input is never trusted: validate pointers, lengths and handles.
- Kernel/userland boundary code must remain easy to audit: explicit struct layouts
  (`#[repr(C)]`), explicit constants, documented offsets.

## Trade-off check

Before simplifying something, ask:

1. Does it change the ABI or observable Windows behaviour? If yes, do not simplify.
2. Does it remove validation, bounds checks or error propagation? If yes, do not.
3. Does it only remove ceremony, duplication or indirection? Then simplify.

## Documentation comments

Public kernel and ABI items get a concise doc comment. Complex hardware sequences
(page-table walks, syscall entry/exit, PE mapping) get a numbered comment block that
matches the steps in the code.
