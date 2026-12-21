---
name: add-win32-api
description: Implement a Win32 API export in a userland DLL (kernel32 and friends) on top of ntdll.
---

# Skill: add a Win32 API

Use when a Windows program needs an exported function such as `WriteFile`,
`GetSystemInfo` or `CreateFileW`. Win32 DLLs are real PE32+ DLLs built from
`userland/<dll>` and call `ntdll` for kernel services.

## Steps

1. **Location** — pick the DLL that owns the API on Windows (`kernel32`, later
   `kernelbase`, `advapi32`, `user32`, ...). Keep each DLL's `lib.rs` under 500 lines:
   split into `mod`s per API family (`file.rs`, `console.rs`, `process.rs`, ...).
2. **Signature** — match the Windows x64 ABI exactly:
   - `#[unsafe(no_mangle)] pub unsafe extern "system" fn Name(args...) -> Ret`
   - Widths matter: `DWORD = u32`, `HANDLE = usize`, `BOOL = i32`, `LPCWSTR = *const u16`,
     `LARGE_INTEGER = i64`. Use `#[repr(C)]` structs for pointers to structs.
3. **Backend** — call `ntdll` through raw-dylib:
   ```rust
   #[link(name = "ntdll", kind = "raw-dylib")]
   extern "system" { fn NtFoo(...) -> i32; }
   ```
   No direct `syscall` instructions in Win32 DLLs.
4. **Error semantics** — on failure set the thread's last error via
   `SetLastError` (`TEB + 0x68`) using `ntstatus_to_win32`; return `FALSE`/`NULL`/
   `INVALID_HANDLE_VALUE` as Windows does. On success clear it where Windows does.
5. **Export** — add `/EXPORT:<Name>` to the DLL's link flags in `xtask` (each DLL has
   an export list there).
6. **Test** — call the API from a genuine sample `.exe` (C via MinGW or a Rust
   sample), verify observable output in QEMU serial log.
7. **Docs** — add the API row to `docs/public/api-reference.md` with status `working`,
   `partial` or `stub`.

## Checklist

- [ ] Exact Windows name and x64 ABI argument order/widths
- [ ] No direct syscalls; goes through `ntdll`
- [ ] Last-error behaviour matches Windows conventions
- [ ] Exported in the PE export table (check with `llvm-readobj --coff-exports`)
- [ ] Verified from a ring-3 sample in QEMU; docs updated
