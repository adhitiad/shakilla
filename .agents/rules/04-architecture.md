# Rule 04 — Architecture and Windows-compatibility layering

## Layering (must be preserved)

```
Windows PE program (.exe)
        | imports
kernel32.dll / kernelbase.dll / other Win32 DLLs     (user mode, real PE DLLs)
        | calls
ntdll.dll                                            (native API + syscall stubs)
        | syscall instruction (Windows x64 ABI: r10, rdx, r8, r9, stack)
Shakilla kernel                                      (NT-style syscalls, PE loader, mm, sched)
```

- `ntdll.dll` is the only component that executes `syscall`. Higher-level DLLs reach
  the kernel by calling `ntdll` exports (use `#[link(name = "ntdll", kind =
  "raw-dylib")]`), never by embedding syscall instructions directly.
- Syscall numbers, NTSTATUS codes and shared structures live in `crates/abi`.
  Changing them requires updating `docs/public/architecture-overview.md` and
  `docs/public/api-reference.md` in the same change.
- The kernel must never trust user pointers. Every syscall copies or validates
  user-memory ranges against the active address space; bad pointers return an error
  status instead of crashing the kernel.
- New processes are real PE images loaded by the PE loader (headers, sections,
  relocations, imports). Do not hardcode fake executables or fake import results.
- Architecture-specific code belongs under `kernel/src/arch/`; Windows structures
  and PE format code belong under `kernel/src/win/` or `kernel/src/loader/`.

## Reality rule

Compatibility claims must be honest and testable:

- "Runs `.exe`" means a genuine PE32+ executable produced by a standard toolchain
  (or the project's tests) is loaded, relocated, has imports resolved and executes
  in ring 3.
- Scripts (`.bat`, `.ps1`, shell scripts) are executed by real interpreters built on
  the same Win32/NT surface; they are not pattern-matched or faked.
- If an API is a stub, mark it as a stub in `docs/public/api-reference.md`.

## Dependencies

- Kernel dependencies stay minimal (`bootloader_api`, `x86_64` helpers, allocator,
  spinlock). Every new kernel crate needs a one-line justification in the docs.
- Userland DLLs are `#![no_std]` Rust `cdylib`s built for `x86_64-pc-windows-msvc`
  with no CRT, emitted as PE32+ DLLs with explicit `/BASE` link args in their
  `build.rs` and exported `#[unsafe(no_mangle)] pub extern "system"` symbols.
