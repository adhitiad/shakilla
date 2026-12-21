# Debugging Guide

Practical notes for debugging Shakilla in QEMU. All temporary files, logs and
GDB scripts go under `E:\opencode\tmp` (`/mnt/e/opencode/tmp` in WSL), never
under `C:` or system `/tmp`.

## Serial console

COM1 (`0x3F8`, 115200 8N1) is the only console. The kernel prints all
diagnostics there, and `xtask` captures the serial log for tests.

```sh
cargo run -p xtask -- run                 # BIOS, interactive serial
cargo run -p xtask -- run --firmware uefi # UEFI
```

`xtask test` writes its serial log to a file-backed serial device and prints
the log between `----- begin serial log -----` and `----- end serial log -----`.
The default log paths used during agent work are
`E:\opencode\tmp\shakilla-test.log` (BIOS) and
`E:\opencode\tmp\shakilla-test-uefi.log` (UEFI).

## Exception dump

The IDT handlers print vector, error code, RIP, CS, RFLAGS, registers and CR2
(for page faults) through COM1, then terminate QEMU with failure code 35.

```sh
cargo run -p xtask -- run -- -- -d int,cpu_reset
```

`-d int` logs every interrupt/exception entry from QEMU itself, which shows
whether a fault occurs before the kernel handler is installed or inside early
boot. Extra arguments after the second `--` are appended to the QEMU command.

## QEMU GDB stub

Start QEMU with the GDB stub (`-s` opens port 1234, `-S` waits for the
debugger) by appending QEMU arguments:

```sh
cargo run -p xtask -- run -- -- -s -S
```

Then connect with `gdb` (or `lldb` with its QEMU remote compatibility). Load
the kernel ELF for symbols:

```text
target/x86_64-unknown-none/debug/shakilla-kernel
```

Typical breakpoints:

- `kernel_main` — verify early boot and memory-map parsing.
- `arch::gdt::init`, `arch::idt::init` — descriptor table setup.
- `loader::load_image`, `loader::map` — PE mapping and page-table state.
- `syscall_dispatch` — inspect the saved `SyscallFrame` (SSN in RAX, args in
  R10/RDX/R8/R9).
- exception handlers — inspect CR2 for page faults.

If QEMU runs through the WSL fallback, forward or expose the GDB port from
inside WSL, or install native QEMU and set `QEMU` to its absolute path.

## Symbol and binary inspection

Use the LLVM tools from `llvm-tools-preview`:

```sh
llvm-objdump -d target/x86_64-unknown-none/debug/shakilla-kernel
llvm-dwarfdump --debug-info target/x86_64-unknown-none/debug/shakilla-kernel
llvm-readobj --file-headers --sections --relocations userland/target/.../hello.exe
```

`llvm-dwarfdump` resolves a faulting RIP to a source line when debug info is
present; `llvm-readobj` confirms PE headers, imports and base relocations.

## Boot test markers

The non-interactive test requires all success markers in serial order
(`KERNEL_OK`, `HELLO_PE_OK`, ... `USER_EXIT_OK`) and rejects failure or
exception markers. QEMU's `isa-debug-exit` must report status 33:

- exit 33 — all markers present, success.
- exit 35 — sample printed `USER_EXIT_FAILURE` or an exception occurred.
- timeout — a blocking operation or missing marker (for example an
  unverified stdin read).

## Known gotchas

- `SYSRET` clobbers RCX with the user RIP. Thread entry therefore passes the
  entry address in R8 and the parameter in R10 via
  `ntdll!RtlUserThreadStartThunk`.
- `swapgs` on syscall entry/exit must match `GS_BASE`/`KERNEL_GS_BASE`; a
  wrong TEB shows up as a `gs:[0x60]` or `gs:[0x68]` page fault.
- The bootloader's low identity mappings are not shared into process page
  tables; supervisor PML4 entries 1..511 come from the live kernel CR3, slot
  0 is private user space (below 512 GiB).
- EFER.NXE must be enabled before any page is mapped with `PAGE_NX`.
- No page-fault fixup or demand paging exists: kernel faults are fatal.
