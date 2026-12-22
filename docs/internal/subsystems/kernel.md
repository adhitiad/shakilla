# Kernel Subsystem

## Module map

| Area | Modules | Responsibility |
| --- | --- | --- |
| Boot | `main.rs`, `process.rs`, `qemu.rs` | Read `BootInfo`, initialize subsystems, load initramfs images, enter ring 3; `isa-debug-exit` helper |
| Arch | `arch/gdt.rs`, `arch/idt.rs`, `arch/interrupts.rs`, `arch/syscall.rs`, `arch/pci.rs` | GDT/TSS, IDT stubs, 8259 PIC + PIT, MSR setup and syscall entry, PCI configuration access |
| Memory | `memory/frame.rs`, `memory/heap.rs`, `memory/paging.rs`, `memory/teardown.rs` | Frame bitmap, kernel heap, 4-level page tables, address spaces, address-space teardown |
| Loader | `loader/pe.rs`, `loader/mod.rs`, `loader/map.rs`, `loader/reloc.rs`, `loader/imports.rs`, `loader/exports.rs`, `loader/tls.rs` | PE loading policy over `shakilla-pe`, mapping, relocations, imports, TLS-callback chaining |
| Windows env | `win/environment.rs`, `win/handles.rs`, `win/mod.rs` | TEB/PEB, process parameters, generation-tagged handle table |
| Scheduler | `sched/` (`thread.rs`, `wake.rs`, `mod.rs`) | Thread objects, run queue, wait targets, system-wide wait evaluation/wakeup, context switch preparation, multi-process switching |
| Syscalls | `syscalls/` (`io`, `files`, `memory`, `time`, `threads`, `tls`, `events`, `exceptions`, `process`, `processes`, `image`, `waits`, `reap`, `directory`, `registry`, `user`) | SSN dispatch, user-pointer validation, per-syscall handlers, image-path validation, zombie reclamation |
| Drivers | `console.rs`, `input.rs`, `drivers/vga.rs`, `usb/` | COM1 serial output, PS/2 keyboard input, VGA text-mode preview, UHCI/UVC/HID enumeration and boot self-tests |
| FS | `fs/initramfs.rs`, `fs/writable.rs`, `fs/mod.rs` | Parse embedded `SHAKFS01` archive; per-process writable in-memory filesystem |

## Boot order

`kernel_main` runs: COM1 console → read `physical_memory_offset` → GDT/TSS →
IDT → PIC/PIT → PS/2 keyboard → physical frame allocator → 32 MiB kernel heap
→ syscall MSRs + EFER.NXE → SSE/x87 → `process::start`.

`process::start` parses the initramfs and loads `System32/ntdll.dll`,
`System32/kernel32.dll` and `Apps/hello.exe`, builds the main user stack, TEB,
PEB and `RTL_USER_PROCESS_PARAMETERS`, installs the process state and enters
ring 3 through a hand-built `IRETQ` frame (chaining any TLS callbacks first).
Later threads are entered through `SYSRET` by the scheduler. The remaining
initramfs entries (`Apps/child.exe`, `Data/sample.txt`) are loaded on demand,
not at boot.

## Syscall ABI

- Windows x64 convention: `RAX` SSN in / NTSTATUS out, args in `R10`, `RDX`,
  `R8`, `R9`, args 5+ at `[user_rsp + 0x28 + 8n]`. `extern "system"` in Rust.
- `STAR`: kernel CS `0x08`, user selector base `0x10` so `SYSRET` loads
  `SS = 0x1B`, `CS = 0x23`.
- `FMASK = 0x47700` masks IF, TF, DF, IOPL, NT, AC on entry.
- Entry does `swapgs`, stores user RSP in the per-CPU block, switches to the
  32 KiB syscall stack, saves a `SyscallFrame` and calls `syscall_dispatch`.
- User pointers are validated in `syscalls/user.rs`: no overflow, below
  `0x0000_8000_0000_0000`, and every page mapped with `PAGE_USER` (plus
  `PAGE_WRITABLE` for kernel writes). Violations return
  `STATUS_ACCESS_VIOLATION`.
- Unknown SSNs return `STATUS_NOT_IMPLEMENTED`.
- The NTSTATUS is delivered through the live `SyscallFrame` the entry stub
  pops into RAX; VEH context restoration uses `Outcome::Frame` so dispatch
  does not overwrite the restored user RAX (TASK-05).
- 32-bit stack parameters are masked by `stack_arg_u32`: the x64 convention
  leaves the upper half of a narrower argument undefined, and reading the full
  slot picks up stale stack garbage (TASK-05 finding T5-13).
- Per-process resource caps: 16384 handles, 256 TLS slots; 64 processes
  system-wide. Exhaustion returns `STATUS_NO_MEMORY` (TASK-05).

SSNs live in `crates/abi/src/lib.rs` and are documented in
[docs/public/architecture-overview.md](../../public/architecture-overview.md)
and [docs/public/api-reference.md](../../public/api-reference.md). Changing
them requires updating both.

## Exceptions and traps

All vectors 0..47 are DPL 0 interrupt gates. Double fault (8) uses `IST1` on a
16 KiB stack; normal ring-3 interrupts land on `RSP0` of the 64 KiB static IRQ
stack. The default handler prints vector, error code, RIP, CS, RFLAGS, GP
registers and CR2 (for vector 14), then exits QEMU with failure status.

There is no demand paging, no kernel page-fault fixup and no SEH. Kernel faults
are fatal.

## Build-time kernel embedding

`kernel/build.rs` copies `target/initramfs.img` into `OUT_DIR` and substitutes
an empty archive when xtask has not produced one, so plain `cargo check` works.
The kernel depends only on `bootloader_api`, `linked_list_allocator`, `spin`,
`shakilla-abi` and `shakilla-pe`.
