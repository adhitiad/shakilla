# 3. Custom NT-style syscall numbers with Windows x64 ABI

- Status: Accepted
- Date: 2026-12

## Context

Real Windows binaries call the real `ntdll.dll` syscall numbers, which are
undocumented and version-specific. Shakilla needs a stable, documentable native
API while keeping the Windows calling convention so real PE code and Rust
`no_std` DLLs can call it.

## Decision

- Define Shakilla's own SSNs (`0x00..0x11`) shared through `crates/abi`.
- Follow the Windows x64 syscall ABI: arguments in `R10`, `RDX`, `R8`, `R9`,
  stack arguments at `[user_rsp + 0x28 + 8n]`, `RAX` = SSN in / NTSTATUS out.
- `ntdll.dll` is the only component that executes `syscall`; higher DLLs call
  `ntdll` exports via `raw-dylib`.

## Consequences

- The syscall table is fully documented in `docs/public/architecture-overview.md`.
- Unmodified Windows `ntdll.dll` is not binary-compatible; this is an explicit
  non-goal for now.
- Higher-level Win32 DLLs can grow without touching the kernel ABI.
