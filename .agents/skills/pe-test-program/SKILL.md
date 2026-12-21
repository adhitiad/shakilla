---
name: pe-test-program
description: Write a genuine Windows PE sample program and include it in the Shakilla initramfs for ring-3 tests.
---

# Skill: PE test program

Every user-visible feature needs a genuine Windows PE32+ program that exercises it in
ring 3. Samples live in `userland/samples/`.

## Option A — C compiled with MinGW-w64 (best for import-table tests)

`userland/samples/hello.c` style, no CRT, import only from `kernel32.dll`:

```c
typedef unsigned int DWORD; typedef void *HANDLE;
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) void __stdcall ExitProcess(DWORD);

void entry(void) {
    HANDLE out = GetStdHandle((DWORD)-11); /* STD_OUTPUT_HANDLE */
    DWORD written = 0;
    const char msg[] = "HELLO_PE_OK\r\n";
    WriteFile(out, msg, sizeof(msg) - 1, &written, 0);
    ExitProcess(0);
}
```

Build flags used by `xtask`:

```text
gcc -nostdlib -nodefaultlibs -fno-stack-protector -fno-asynchronous-unwind-tables \
    -O2 -Wl,--subsystem,console -Wl,--entry,entry -Wl,--image-base,0x140000000 \
    -o hello.exe hello.c -lkernel32
```

## Option B — Rust `no_std` PE (for complex samples)

Build for `x86_64-pc-windows-msvc` with `/ENTRY:entry /NODEFAULTLIB /SUBSYSTEM:CONSOLE`,
import `kernel32` via `raw-dylib`, panic = abort.

## Adding the sample to the image

1. Put the source under `userland/samples/<name>.c` (or crate under `userland/samples/`).
2. In `xtask`, compile it and add it to the initramfs at `Apps/<name>.exe`.
3. Boot with the sample as the init program (or a launcher config once available).
4. Ensure the sample prints a unique marker (e.g. `HELLO_PE_OK`) and calls
   `ExitProcess(0)`; extend `xtask test` to require the marker.
5. Verify in QEMU and paste the serial log in the final report.

## Checklist

- [ ] Genuine PE32+ with import table (check `llvm-readobj --coff-imports`)
- [ ] No CRT dependency; only imports APIs that exist in our DLLs
- [ ] Prints a unique marker and exits through `ExitProcess`
- [ ] Added to initramfs and checked by `xtask test`
