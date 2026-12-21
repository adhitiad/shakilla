---
name: add-syscall
description: Add or change a Shakilla syscall end-to-end (ABI number, ntdll stub, kernel handler, docs, test).
---

# Skill: add a syscall

Use when a kernel service must be exposed to user mode. Syscalls follow the Windows
x64 convention: arguments in `r10, rdx, r8, r9`, then `[rsp+0x28]...`; `rax` holds
the SSN on entry and the NTSTATUS on return. `ntdll.dll` is the only caller.

## Steps

1. **ABI** — `crates/abi/src/lib.rs`
   - Add `pub const SSN_NT_<NAME>: u32 = ...;` (next free number, never reuse).
   - Add shared structs/constants if needed (`#[repr(C)]`).
2. **ntdll** — `crates/wincompat/ntdll/src/lib.rs`
   - `syscall_stub!(Nt<Name>, shakilla_abi::SSN_NT_<NAME>);`
3. **Kernel handler** — `kernel/src/syscalls/` (keep every file < 500 lines)
   - Implement `pub fn nt_<name>(ctx: &mut SyscallContext) -> i32` (or a typed helper).
   - Validate handles and every user pointer (use the user-memory helpers) before
     dereferencing. Never panic on bad input; return an NTSTATUS.
   - Fill `IO_STATUS_BLOCK` for I/O calls when the NT signature requires it.
4. **Dispatch** — register the SSN in the kernel syscall dispatcher table.
5. **Test** — add a sample under `userland/samples/` or extend an existing one so the
   syscall is executed in ring 3; print a marker such as `<NAME>_OK`.
6. **Docs** — update the syscall table in
   `docs/public/architecture-overview.md` and status in
   `docs/public/api-reference.md`.
7. **Verify** — `cargo run -p xtask -- lint && cargo run -p xtask -- test`.

## Checklist

- [ ] SSN added to `crates/abi`, never renumbered
- [ ] `ntdll` stub is a naked function: `mov r10, rcx; mov eax, SSN; syscall; ret`
- [ ] Stack arguments read from the saved user RSP (offset `0x28 + 8*n`)
- [ ] All user pointers validated (range, canonical, mapped, user-accessible)
- [ ] Errors returned as NTSTATUS; no kernel panic path from user input
- [ ] Sample exercises it in QEMU; docs updated
