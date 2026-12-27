# Shakilla Architecture

This document describes what the current Shakilla kernel actually implements.
Anything not listed here is not implemented yet (see
[docs/internal/roadmap.md](../internal/roadmap.md)).

## Windows compatibility layers

Shakilla maps the Windows ecosystem onto its own kernel services with four
layers. The table below maps each layer to the modules that implement it and
the current status.

| Layer | Modules | Status |
| --- | --- | --- |
| 1. Standalone `no_std` kernel | `kernel/` (arch, memory, scheduler, syscalls) | Implemented: paging, frame allocator, kernel heap, cooperative/syscall-bound scheduler, spinlocks. Synchronization covers events and thread/process waits; mutexes and richer object semantics are missing. |
| 2. PE/COFF loader | `crates/pe/` + `kernel/src/loader/` | Implemented for PE32+ x86_64: header validation, section mapping, base relocations, import resolution by name/ordinal, TLS-callback invocation (`loader/tls.rs`, verified end-to-end by the hand-built `Apps/tls_fixture.exe` — see the PE loader section). Forwarded exports, delay-load imports, bound imports and API sets are not implemented (images advertising them are rejected). |
| 3. NT/Win32 compatibility | `crates/wincompat/ntdll`, `crates/wincompat/kernel32`, `kernel/src/syscalls/` | Implemented subset: Shakilla SSNs `0x00..0x25` (with reserved gaps documented in ABI), console/files/thread/memory/TLS/event/VEH/process APIs, generation-tagged handle tables and process/thread lifecycle (TASK-06). `kernelbase`, APCs, object reference counting and most Win32 surface are missing. |
| 4. ABI and execution environment | `kernel/src/arch/`, `kernel/src/win/environment.rs`, `kernel/src/sched/` | Implemented: Microsoft x64 ABI (`extern "system"`), TEB/PEB/`RTL_USER_PROCESS_PARAMETERS`, per-thread stacks/TEBs, ring-3 entry and `SYSRET`. SEH/unwind and full PEB coverage are missing; TLS-callback invocation is verified end-to-end (TASK-04 fixture image, `TLS_CALLBACK_OK` marker). |

Per-subsystem status with its evidence, last verified commit and review cadence
is tracked in [docs/internal/status.md](../internal/status.md); the layer
statuses above must agree with it.

## Boot flow

1. `bootloader` 0.11.17 builds a BIOS or UEFI disk image containing the kernel
   ELF. Boot configuration uses the default framebuffer, dynamic physical
   memory mapping and a 256 KiB kernel stack.
2. `kernel_main` (in `kernel/src/main.rs`) runs in order:
   - initialize COM1 serial console (`console::init`);
   - read `physical_memory_offset` from `BootInfo`;
   - load GDT/TSS (`arch::gdt::init`) and IDT (`arch::idt::init`);
   - remap the 8259 PIC and program the 100 Hz PIT (`arch::interrupts::init_pic`);
   - calibrate the monotonic performance clock and run its self-tests
     (`perf::clock::init`): ordered TSC calibrated against 64 PIT ticks with a
     tested 100 Hz PIT fallback (`CLOCK_OK`, `CLOCK_FALLBACK_OK`);
   - initialize the physical frame bitmap (`memory::frame::init`) and 32 MiB
     kernel heap (`memory::heap::init`);
   - program syscall MSRs and EFER.NXE (`arch::syscall::init`);
   - enable SSE/x87 in CR0/CR4 (`arch::enable_sse`);
   - probe the calling CPU's features, topology and cache geometry
     (`arch::cpu::init_this_cpu`; AVX-family features stay off until the OS
     enables the matching XSAVE state);
   - enumerate PCI and initialize USB (`arch::pci::pci_init`, `usb::usb_init`,
     `usb::usb_enumerate_devices`);
   - bring up the driver framework (`drivers::framework::init`): the framework
     self-test runs first (`DRIVER_MODEL_OK` is a required marker), then PCI
     and platform devices are registered, drivers are bound and started (VGA
     text mode, PS/2 keyboard, UHCI adoption) or probed (ATA PIO);
   - print the boot `[mem]` snapshot and run the boot-time memory invariant
     self-test (`memory::selftest::run`, TASK-10), which prints
     `MEM_SELFTEST_OK` or `MEM_SELFTEST_FAIL <check>` and exits QEMU on
     failure;
   - discover the ACPI interrupt topology (`arch::acpi::discover`) and start
     application processors, print the per-CPU capability table and the
     logical-to-core mapping (`arch::cpu::print_summary`, `CPU_INFO_OK`), then
     discover the ACPI power registers
     (`power::init`: FADT PM1 control blocks, reset register and the DSDT
     `\_Sx_` sleep types);
   - hand control to `process::start`.
3. `process::start` parses the embedded initramfs, loads `System32/ntdll.dll`,
   `System32/kernel32.dll` and `Apps/hello.exe` into a new address space,
   creates the main user stack/TEB/PEB/process parameters, prints `KERNEL_OK`,
   installs the process state with the main thread, sets user GS base and enters
   ring 3 with a hand-built `IRETQ` frame (CS `0x23`, SS `0x1B`, RFLAGS `0x202`,
   RSP `STACK_TOP - 8`). User-created threads are started later by the
   scheduler through `SYSRET`.

The embedded initramfs is produced by `xtask` at `target/initramfs.img` and
copied into the kernel build's `OUT_DIR` by `kernel/build.rs`, which also
substitutes an empty archive so plain `cargo check` does not require xtask.

## Memory management

### Physical frames (`memory/frame.rs`)

- A bitmap covers 16,777,216 frames of 4 KiB each (64 GiB addressable), with
  a second `usable` bitmap marking frames released from bootloader `Usable`
  regions (4 MiB BSS total).
- `init` starts with all frames marked used, then releases usable regions from
  the bootloader memory map; physical frames below 1 MiB are always reserved.
  Each distinct usable bank is reported (`[mem] usable bank N: ...`) and
  counted in `FrameStats.usable_banks`; memory is never assumed contiguous.
- `alloc_frame` returns a zeroed frame, scanning round-robin.
  `alloc_frame_below(limit)` never returns a frame at or above a physical
  address limit and backs the DMA32 requirement of UHCI (32-bit bus-mastering)
  in `usb/`. `free_frame`
  returns `Result<(), FreeError>` and rejects unaligned, out-of-range, reserved
  and already-free frames (`Unaligned`, `OutOfRange`, `Reserved`,
  `DoubleFree`) with counters; `reserve_contiguous` requires an actual run of
  the requested length and is used only for the boot-time kernel heap.
- `frame::stats()` exposes total/free/used/peak frames and allocation, failure,
  free, double-free, invalid-free and contiguous-reservation counters.
- Physical memory is accessed through the bootloader's direct map
  (`phys_to_virt(pa) = pa + PHYS_OFFSET`).

### Kernel heap (`memory/heap.rs`)

32 MiB of contiguous physical frames exposed through the direct map, managed
by `linked_list_allocator::LockedHeap` as the global allocator. `heap::stats()`
reports total, used and free bytes; the heap is fixed for the kernel lifetime
under the documented capacity policy (TASK-14 Phase C): the workload peaks at
~8.5 MiB of 32 MiB, per-process caps bound growth, and the revisit trigger is
sustained use above ~16 MiB.

### Fast memory fill/copy (`memory/fastmem/`)

Every frame handed out is zeroed through `fastmem::zero`, so one page-sized
fill sits on every allocation path (including demand-zero faults). Three
implementations share one contract: a scalar reference, an SSE2 `movdqu`
variant (XMM0 saved/restored around use, since the kernel borrows the running
thread's FPU registers) and ERMS `rep stosb`/`movsb` string instructions.
Dispatch is decided once per boot from the CPU capability record: SSE2 is
preferred because QEMU measurements show it about 2x the scalar reference and
faster than `rep` with and without ERMS; ERMS is only the fallback when SSE2
is not reported, and the scalar path remains authoritative when nothing is
reported. A differential suite checks every variant against the scalar
reference for aligned/unaligned, zero-length, boundary and pseudo-random
contents with guard bytes (`FASTMEM_OK`).

### Paging (`memory/paging.rs`)

- 4-level x86_64 page tables; `AddressSpace` owns the physical address of its
  PML4 (`root`).
- `AddressSpace::new(kernel_root)` copies present supervisor-only PML4 entries
  from indices 1..511 and leaves PML4 slot 0 private for user space. All
  current user mappings live below 512 GiB (`0x0000_0080_0000_0000`), inside
  slot 0: user stack, TEB/PEB, heap and images. The bootloader's low identity
  mappings in slot 0 are deliberately not shared.
- Intermediate page tables are allocated with `PRESENT | WRITABLE | USER`.
  Leaf permissions come from `PAGE_USER`, `PAGE_WRITABLE` and `PAGE_NX` as
  requested by the loader, environment setup or syscalls. `map_page`,
  `protect_page` and `unmap_page` reject addresses at or above
  `0x0000_8000_0000_0000`; `walk_user_leaf` refuses to follow supervisor or
  huge intermediate entries, so shared kernel mappings cannot be modified or
  unmapped by a process.
- A failed `map_page` frees every intermediate table it created and clears the
  parent entries; `map_new_page` also frees its leaf, so partial mappings
  leave no tables, translations or frames behind.
- `unmap_page` reclaims intermediate tables bottom-up once they are empty
  (demand-zero markers keep their table alive). Every present-to-absent,
  permission or present-mapping change invalidates the local TLB entry when
  the changed space is current; no PCID is used, so a CR3 load flushes the
  TLB too. Remote shootdown is not implemented and multi-core page-table
  mutation stays disabled until TASK-13 provides it (contract:
  [Phase E TLB note](../internal/processing/task-14-phase-e-tlb-contract.md)).
- `map_page`, `map_new_page`, `protect_page`, `unmap_page`,
  `is_range_free`, `find_free_region` and byte/u16/u32/u64 read/write helpers
  operate through the direct physical map. Kernel-side `write_bytes` patches
  through the direct map regardless of the leaf permission, which is how the
  loader writes sections and then applies final protections and how it patches
  relocations/IAT entries on read-only pages.
- EFER.NXE is enabled before any NX page is used.

### Virtual-memory areas (`memory/vm/`)

TASK-14 Phase A adds an explicit VMA model: `ProcessState.vm` holds sorted,
non-overlapping areas `{ base, size, reservation, state, protect, kind }` where
state is Reserved (range owned, no page mapped) or Committed. The base-0 search
consults the VMA list as well as the page tables, so reserved-but-unmapped
ranges are never reused. Committed private anonymous pages are demand-zero:
the first access is served with a zeroed page by the #PF handler, and syscall
buffers are prefaulted the same way. Only user not-present faults compatible
with the page protection are resolved; protection violations and kernel faults
are never masked. Images, the main stack, its guard, TEB/PEB/parameters,
the trampoline and created-thread stacks/TEBs are registered as fixed areas
that the allocator cannot modify. Every stack has a reserved 64 KiB guard below
it (no page mapped); stack sizes stay bounded (main 1 MiB, threads up to
16 MiB). Details and invariants:
[docs/internal/subsystems/memory.md](../internal/subsystems/memory.md).

### Invariants, diagnostics and tests

- Frame ownership, zeroing on `alloc_frame`, reserved regions, contiguous-run
  boundaries, page-table ownership/rollback, user/supervisor/NX permissions
  and teardown isolation are documented in
  [docs/internal/subsystems/memory.md](../internal/subsystems/memory.md).
- `memory::snapshot()`/`memory::print_snapshot(tag)` emit `[mem]` lines with
  frame counters (total/free/used/peak, alloc/free/rejection and contiguous
  counters) and heap total/used/free at `boot`, `after_selftest` and `exit`.
- `memory::selftest::run()` runs before user mode and exercises frame
  allocate/free, rejection paths, zeroing, exhaustion, fragmentation,
  contiguous boundaries, permission/isolation transitions, partial-map rollback
  under real exhaustion and 16 address-space lifecycle rounds, restoring the
  exact baseline frame count. `MEM_SELFTEST_OK` is required by `xtask test`.
- `Apps/hello.exe` includes `conformance_mem.c` for user-mode stress:
  VirtualAlloc/VirtualFree churn, small-stack thread create/wait/close cycles
  and child process create/wait/close cycles with live parent allocations. It
  prints `MEM_STRESS_OK`, also required by `xtask test`.
- TASK-14 remaining limits (fixed 4 MiB bitmap metadata, fixed 32 MiB heap,
  no copy-on-write/swap/huge pages, no page reclamation, no remote TLB
  shootdown, no pinned-memory accounting) are recorded in the memory
  subsystem note.

### Upper canonical memory layout

| Virtual range / address | Purpose |
| --- | --- |
| `0x0000_0080_0000_0000` | User address limit (exclusive) |
| `0x1400_0000_000` | Preferred base of `Apps/hello.exe` (5 GiB) |
| `0x1800_0000_000` | Preferred base of `ntdll.dll` (6 GiB) |
| `0x1802_0000_000` | Preferred base of `kernel32.dll` (from `/BASE`) |
| `0x4000_0000`..`0x4100_0000` | First created-thread user stack (grows downward) |
| `0x5000_0000`..`0x5010_0000` | Main user stack |
| `0x6000_0000` | Main TEB |
| `0x6100_0000` | Created-thread TEB pool (one page per thread) |
| `0x6000_1000` | PEB |
| `0x6000_2000` | `RTL_USER_PROCESS_PARAMETERS` |
| `0x6000_3000`..`0x6000_5000` | UTF-16 strings arena (image path, command line, DLL path) |
| `0x7000_0000`..`0x7F00_0000` | Zero-based `VirtualAlloc` search window, 64 KiB granularity |
| `0x1_0000_0000`..`0x3_0000_0000` | Fallback image base window when a preferred base is occupied |
| `0x1000_0000_0000` | Kernel image virtual base (shared from index 32) |
| `0x1800_0000_0000` | Bootloader kernel stack region (shared from index 192) |
| `0x2800_0000_0000` | Physical-memory direct map (shared from index 80) |

### Descriptor tables (`arch/gdt.rs`, `arch/idt.rs`)

GDT layout:

| Selector | Entry |
| --- | --- |
| `0x00` | Null |
| `0x08` | Kernel code (64-bit, DPL 0) |
| `0x10` | Kernel data (DPL 0) |
| `0x18` | User data (DPL 3); `SYSRET` loads `0x1B` |
| `0x20` | User code (64-bit, DPL 3); `SYSRET` loads `0x23` |
| `0x28` | 16-byte 64-bit TSS descriptor |

The TSS sets `RSP0` to the top of a 64 KiB static IRQ stack (used when an
interrupt or exception arrives from ring 3) and `IST1` to a 16 KiB
double-fault stack.

The IDT has vectors 0..47 installed as DPL 0 interrupt gates (clears IF on
entry). Vector 8 (double fault) uses IST1. The 8259 PIC is remapped to vectors
`0x20..0x2F`; only IRQ0 (PIT, 100 Hz) and IRQ1 (keyboard) are unmasked. IRQ0
increments `interrupts::TICKS`; IRQ1 reads port `0x60`, stores it in
`LAST_SCANCODE` and feeds `input::irq1`, which translates make codes into the
kernel keyboard buffer.
Exceptions print vector, error code, RIP, CS, RFLAGS, register dump and a
structured `[pf]` line (CR2, class, access bits) through COM1, then terminate
QEMU with failure code 35. Kernel faults are fatal. User not-present faults on
committed anonymous pages are served demand-zero before the VEH path; no other
fault is fixed up.

### Console (`console.rs`)

COM1 (`0x3F8`), 115200 baud, 8N1, polled transmitter with FIFO enabled.
`\n` is translated to `\r\n`. All kernel diagnostics and user output go to
serial.

### Keyboard input (`input.rs`)

`input::init` enables the PS/2 controller and the keyboard, then clears any
firmware leftovers. IRQ1 is dispatched through the driver framework to the
PS/2 keyboard driver, which reads port `0x60` and translates the scancode into
the kernel keyboard buffer. The US layout table covers letters, digits,
punctuation, space, Enter and Backspace; Shift and Caps Lock adjust case.
Separately, xHCI HID keyboards deliver 8-byte boot reports through a polled
interrupt-IN TRB ring (`usb/xhci/interrupt.rs`): `usb_poll()` drains the
completion event, re-arms the TRB and dispatches the report to the HID
keyboard handler (`[USB HID] Key: ...`). `NtReadFile` on stdin reads COM2
(`0x2F8`), not the PS/2 buffer, and blocks until the requested bytes arrive or
a bounded timeout elapses (~10 s, measured on the PIT tick clock). The timeout
exists so the QEMU stdin test never hangs forever when the injector does not
deliver a byte: it fails fast and the guest reports `STDIN_FAIL`, which the
test harness treats as a failure marker. The automated QEMU test exposes COM2
as a TCP chardev socket (identical on the native and WSL execution paths,
default port `45458`, overridable with `SHAKILLA_STDIN_PORT`) and injects the
test byte through it after the guest prints `STDIN_READY`; the guest
acknowledges with `STDIN_OK`.

### UVC streaming negotiation (`usb/uvc_negotiate.rs`, `usb/uvc_stream.rs`)

`uvc_start_stream()` proposes the first advertised VideoStreaming format,
frame and default frame interval. On the zero-bandwidth alternate setting it
sends `VS_PROBE_CONTROL` with `SET_CUR`, reads the device's answer with
`GET_CUR`, then commits that exact answer with `SET_CUR` to
`VS_COMMIT_CONTROL`. The control payload size follows `bcdUVC`: 26 bytes
for UVC 1.0, 34 bytes for UVC 1.1-1.4, and 48 bytes for UVC 1.5+ (the unused
UVC 1.5 extension bytes are zeroed on SET_CUR and ignored on GET_CUR). The answer is validated against the parsed
formats/frames and must carry a nonzero frame interval, max video frame size
and max payload transfer size. The committed maximum frame size bounds the
frame assembler and the maximum payload size selects the isochronous packet
size (clamped to the endpoint and UHCI limits). A failed probe or commit fails
stream start; the streaming alternate setting is only entered after commit.
QEMU has no physical UVC camera, so the boot self-test drives PROBE/COMMIT
through a mock control transfer; no real camera has been verified.

### Baseline JPEG / MJPEG decode (`usb/jpeg/`)

MJPEG frames are decoded by a small baseline JPEG decoder in `usb/jpeg/`. It
parses SOI, DQT, DHT, SOF0, DRI and SOS segments and decodes the single
interleaved entropy scan: canonical Huffman decode with `0xFF00` byte
unstuffing and restart-marker alignment, dequantization, a fixed-point 8x8
integer IDCT (2^16-scaled cosine basis), nearest-neighbour chroma upsampling
for 4:4:4, 4:2:2 and 4:2:0 sampling, and BT.601 YCbCr-to-RGB24 conversion that
matches the YUY2 path. The standard ITU T.81 Annex K Huffman tables are
preloaded so frames that omit DHT still decode. 8-bit precision, grayscale and
three-component images are supported; progressive (SOF2), arithmetic, 12-bit,
CMYK and multi-scan streams are rejected with a descriptive error. Output is
bounded by a 4-megapixel pixel limit on top of the 1 MiB assembled-frame cap.

QEMU has no physical UVC camera, so the decoder is proven by a boot self-test
that feeds real encoder output (libjpeg via Pillow): four solid-colour
quadrants at 4:4:4, 4:2:2 and 4:2:0, a grayscale gradient, plus rejection of a
progressive stream, a stream-dimension mismatch, truncated data and non-JPEG
input. A pass prints `UVC_MJPEG_OK`. No real camera MJPEG stream has been
verified.

### UVC frame consumer (`usb/uvc_consumer.rs`, `usb/uvc_bmp.rs`)

The syscall dispatcher polls USB and then drains completed UVC frames through
`uvc_take_decoded_frame()`. Decoded RGB24 frames (YUY2 and MJPEG) are encoded
as bottom-up 24-bit BMP files and written into the current process's writable
in-memory filesystem under `C:\Shakilla\UVC\frame_NNNN.bmp`; formats without a
decoder are stored verbatim as `.raw`. Capture slots form a bounded ring
(8 slots, at most one file per slot and extension). Decoded frames are also
downscaled into an 80x25 VGA text-mode colour mosaic. Because QEMU has no UVC
camera, `usb_init()` runs a synthetic boot self-test over descriptor parsing,
PROBE/COMMIT negotiation (mock control transfers), payload assembly, YUY2 and
MJPEG decode, the bounded frame buffer, BMP output/readback and VGA preview
cells; it prints `UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK` and
`UVC_MJPEG_OK`.

## Driver framework (`drivers/framework/`)

TASK-15 replaces ad hoc, device-specific growth with an explicit device/driver
model. The full contract and the versioned hardware support matrix live in
[docs/internal/subsystems/drivers.md](../internal/subsystems/drivers.md).

- `Device` is an immutable identity (PCI address or platform name,
  vendor/device, class/subclass/prog-if) plus owned resources (MMIO, I/O ports,
  IRQ line, DMA address limit). PCI functions are discovered from configuration
  space and their BARs are decoded and sized.
- `Driver` supplies a matching rule and the lifecycle `probe -> start ->
  suspend/resume -> stop -> remove`. The registry enforces a legal state
  machine and binds at most one driver per device, so every resource has a
  single owner.
- Interrupt registration (`irq::register`/`dispatch`) and a bounded
  deferred-work queue (`defer` in IRQ context, `drain_deferred` at the syscall
  boundary where interrupts are already disabled) are the concurrency
  primitives drivers use.
- `DmaBuffer` owns physically contiguous zeroed frames below a device's
  address limit and frees them on drop; x86_64 DMA is cache-coherent.
- `drivers/display` defines the framebuffer/GPU contract: a pitch-aware,
  bounds-checked surface with `Rgb`/`Bgr`/`Gray` formats and a
  `DisplayDevice` trait (`surface_info`, `surface`, `present`). The boot
  framebuffer driver adopts the firmware mapping and prints
  `FRAMEBUFFER_OK WxH`.
- PCI MSI/MSI-X capabilities are discovered (vector counts, MSI-X table
  location) and logged during PCI enumeration. MSI-X delivery is implemented
  for the NVMe completion queue (dynamic IDT vectors `0x50..0x5F`, BSP local
  APIC enabled before driver binding, LAPIC EOI, interrupt-driven I/O
  completions). MSI (non-X) delivery is verified with QEMU's `edu` test device
  (`MSI_OK`). QEMU's AHCI cannot signal MSI, so the AHCI driver is
  interrupt-driven over its legacy INTx line instead.
- The boot self-test exercises the model with a mock driver and prints
  `DRIVER_MODEL_OK`, a required `xtask test` marker.

Current framework-managed devices: VGA text console, PS/2 keyboard, UHCI host
controller (adopted from the USB subsystem), ATA PIO disk (legacy-owned by the
filesystem volume), virtio-blk over the legacy virtio PCI transport (sync + bounded
async slot path exposed through the `kernel/src/block_io/` contract), polled
AHCI and NVMe storage controllers, AC'97 audio output, xHCI (EP0 enumeration
plus polled HID interrupt-IN endpoint), and the firmware linear framebuffer
through the display contract. Storage, networking, xHCI bulk/isochronous
endpoints, graphics, audio capture and peripheral milestones are tracked in the
support matrix.

## Syscall interface (`arch/syscall.rs`, `syscalls/`)

MSRs:

- `STAR[47:32] = 0x08` (kernel CS); `STAR[63:48] = 0x10` so `SYSRET` produces
  SS `0x1B` and CS `0x23`.
- `LSTAR = syscall_entry`.
- `FMASK = 0x47700` clears IF, TF, DF, IOPL, NT and AC on entry.
- User mode has `GS_BASE = TEB`, `KERNEL_GS_BASE = &PER_CPU`. Entry executes
  `swapgs`; the kernel uses `GS` as a per-CPU block (offset 0: syscall stack
  top, offset 8: saved user RSP) and `SYSRET` executes `swapgs` after restoring
  user registers. The syscall stack is a static 32 KiB area.

Register ABI follows Windows x64:

| Register | Meaning |
| --- | --- |
| `RAX` | SSN on entry, NTSTATUS on return |
| `R10` | Argument 1 |
| `RDX` | Argument 2 |
| `R8` | Argument 3 |
| `R9` | Argument 4 |
| `[user_rsp + 0x28 + 8*n]` | Argument 5+ (`n = 0` for arg 5) |
| `RCX`, `R11` | Clobbered (user RIP/RFLAGS saved by `SYSCALL`/`SYSRET`) |

The entry stub saves user RSP in the per-CPU scratch slot, switches to the
syscall stack, builds a `SyscallFrame`, calls `syscall_dispatch` through the
System V ABI used by the kernel target, writes the return status into
`frame.rax`, restores registers and returns with `sysretq`.

User pointers are validated by `syscalls/user.rs`: ranges must not overflow,
must stay below `0x0000_8000_0000_0000`, and every covered page must be mapped
with `PAGE_USER` (plus `PAGE_WRITABLE` when the kernel writes). Failures return
`STATUS_ACCESS_VIOLATION`; unknown SSNs return `STATUS_NOT_IMPLEMENTED`.

Stack arguments declared 32-bit in the stub signature (`ULONG`/`DWORD`) are
read through `stack_arg_u32`, which masks the slot to 32 bits: the x64
convention leaves the upper half of a narrower argument undefined, and reading
the full slot picks up stale stack garbage from earlier, deeper calls (a
TASK-05 audit finding that made `NtWriteFile`/`NtReadFile` reject legitimate
lengths). Pointer and `SIZE_T` arguments use the full 64-bit `stack_arg`.

The NTSTATUS is delivered through the live `SyscallFrame` the entry stub pops
into RAX; handlers that rewrite the frame themselves (the VEH context
restoration) return `Outcome::Frame` so dispatch does not overwrite the
restored user RAX.

Per-process resource caps bound kernel heap growth from one misbehaving
process: 16384 handles (`win/handles.rs`), 256 TLS slots, 64 processes
(`syscalls/processes.rs`); exhaustion returns `STATUS_NO_MEMORY`.

### Syscall table

| SSN | Name | Arguments | Behavior |
| --- | --- | --- | --- |
| `0x00` | `NtTerminateProcess` | `(ProcessHandle, ExitStatus)` | Only `CURRENT_PROCESS` (`usize::MAX`). Terminates **only the calling process** (K3): its threads become Exited, waiters on its process/thread handles wake system-wide via `sched::wake::wake_waiters`, and if another process has a runnable thread the scheduler switches to it — the parent run continues after a child's `ExitProcess`. With no other process to run, the whole run ends: status 0 prints `USER_EXIT_OK` and exits QEMU with `0x10` (host code 33); nonzero prints `USER_EXIT_FAILURE` and exits with `0x11` (host code 35). |
| `0x01` | `NtWriteFile` | `(FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock, Buffer, Length, ByteOffset, Key)` | Console handles (`0x100`–`0x102`) copy the user buffer in 4 KiB chunks to COM1 (max 16 MiB), then write `Status = STATUS_SUCCESS` and `Information = Length` into the user `IO_STATUS_BLOCK` (16 bytes). Writable in-memory file handles append at the handle offset (`Information` = bytes written); initramfs handles return `STATUS_ACCESS_DENIED`; unknown handles return `STATUS_INVALID_HANDLE`. Event/APC/ByteOffset/Key ignored. |
| `0x02` | `NtReadFile` | `(FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock, Buffer, Length, ByteOffset, Key)` | Reads from an opened initramfs or writable in-memory file handle into the user buffer and fills `IO_STATUS_BLOCK`; a read at EOF succeeds with 0 bytes. `HANDLE_STDIN` reads COM2 (`0x2F8`) and blocks until the requested bytes arrive or a bounded timeout (~10 s on the PIT tick clock) elapses; on timeout it returns `STATUS_IO_ERROR` so the caller observes a failed read (`STDIN_FAIL`) rather than hanging. The automated QEMU test feeds bytes through the COM2 chardev socket. Event/APC/ByteOffset/Key ignored. |
| `0x03` | `NtClose` | `(Handle)` | Closes kernel-created table handles (`0x200` and above); removing a slot advances its 16-bit generation so the closed handle value is permanently stale. The three standard handles are accepted and remain valid. Unknown/stale handles return `STATUS_INVALID_HANDLE`. Handle values with any bit 32..63 set are rejected as invalid aliases (TASK-06 review fix). Close-during-wait (deviation D10): closing a handle wakes every thread of the calling process blocked on a wait created from it with `STATUS_INVALID_HANDLE`. |
| `0x04` | `NtAllocateVirtualMemory` | `(ProcessHandle, BaseAddress*, ZeroBits, RegionSize*, AllocationType, Protect)` | `CURRENT_PROCESS` only. Requires `ZeroBits <= 16`; `AllocationType` may be `MEM_RESERVE`, `MEM_COMMIT` or both (`0x3000`); other bits (`MEM_TOP_DOWN`, `MEM_RESET`, ...) return `STATUS_NOT_SUPPORTED` and an empty type returns `STATUS_INVALID_PARAMETER`. `MEM_COMMIT` without `MEM_RESERVE` requires an explicit base. `Protect` must be one of `PAGE_NOACCESS`, `PAGE_READONLY`, `PAGE_READWRITE`, `PAGE_EXECUTE`, `PAGE_EXECUTE_READ`, `PAGE_EXECUTE_READWRITE`; `PAGE_EXECUTE_READWRITE` is rejected because W^X holds for every user mapping. Size 1..=256 MiB rounded up to pages. Base 0 picks the first slot in `0x7000_0000..0x7F00_0000` (64 KiB granularity) free in the VMA list and the page tables; an explicit base must be page-aligned, free, and fit below the user limit. Reserve records the range without mapping; commit records demand-zero pages with the requested protection (a zeroed frame is materialized on first access). Writes back the aligned base and size. |
| `0x05` | `NtFreeVirtualMemory` | `(ProcessHandle, BaseAddress*, RegionSize*, FreeType)` | `CURRENT_PROCESS` only. `MEM_RELEASE` (`0x8000`) requires `RegionSize == 0` and the base of an allocator-created reservation: unmaps committed pages, frees the frames and removes the whole reservation. `MEM_DECOMMIT` (`0x4000`) requires a non-zero size and releases the pages of the range while keeping the reservation. Other free types, unrecorded bases and fixed kernel regions return `STATUS_INVALID_PARAMETER`. |
| `0x06` | `NtDelayExecution` | `(Alertable, DelayInterval*)` | Reads the signed 64-bit interval in 100 ns units. Negative = relative to now (rounded up to PIT ticks, at least one), positive = absolute tick count since boot, zero = return immediately. Blocks the calling thread with a deadline-only `WaitObject`, so another runnable thread or process runs while it sleeps; the scheduler halts around `HLT` until the nearest deadline only when no thread is runnable. `Alertable` is ignored (no APC delivery). |
| `0x07` | `NtQueryPerformanceCounter` | `(Counter*, Frequency*)` | Either pointer may be null. Writes `TICKS * 100_000` as the counter and `10_000_000` (10 MHz virtual frequency) as the frequency. Resolution is limited by the 100 Hz PIT to 10 ms ticks. |
| `0x08` | `NtCreateThread` | `(ThreadHandle*, StackSize, StartAddress, Parameter, CreationFlags, ThreadId*)` | Shakilla's own simplified thread creation. TID space exhaustion is rejected before mapping changes. Maps a 1 MiB user stack (or the requested page-aligned size, max 16 MiB; the round-up is checked) as whole 1 MiB slots and a TEB, writes the actual caller `pid` into the TEB's `ClientId.UniqueProcess`, and queues the thread as Ready (or Suspended when `CREATE_SUSPENDED` is set). Other flags return `STATUS_NOT_SUPPORTED`. A stack/TEB range overlapping an existing mapping returns `STATUS_CONFLICTING_ADDRESSES` instead of overwriting it. The handle is installed before user-visible output writes; on any write failure the handle and mappings are rolled back (`ht::remove`, `unmap_and_free`) before returning. |
| `0x09` | `NtExitThread` | `(ExitStatus)` | Marks the calling thread Exited, wakes every thread waiting on its handle system-wide through `sched::wake::wake_waiters` (including a parent's cross-process thread handle and multi-object waits) and schedules another thread of the same process. When the calling thread was the process's last live thread, the process itself terminates with the thread's exit code (K3): process-handle waiters wake system-wide and, if no other process has a runnable thread, the run ends. |
| `0x0A` | `NtWaitForSingleObject` | `(Handle, Alertable, Timeout*)` | Waits on thread handles (satisfied when Exited), event handles (satisfied when signaled) and process handles (satisfied when all the target's threads exited). The handle is resolved at block time to a stable target (`Process(pid)`, `Thread{pid, tid}` or `Event{pid, handle}`), and wakeups are evaluated system-wide by `sched::wake::wake_waiters` (including parent-owned child handles). `Timeout` is a `LARGE_INTEGER` in 100 ns units following the NT convention (K2): negative = relative interval converted to ticks, zero = poll (return now), positive = absolute PIT ticks, null = infinite; `kernel32` passes negative relative values. Already-satisfied handles return immediately (and consume an auto-reset event). All other/stale handle types return `STATUS_INVALID_HANDLE`; close-during-wait wakes the waiter with `STATUS_INVALID_HANDLE` (D10). |
| `0x0B` | `NtCreateFile` | `(FileHandle*, DesiredAccess, ObjectAttributes, IoStatusBlock, AllocationSize*, FileAttributes, ShareAccess, CreateDisposition, CreateOptions, EaBuffer*, EaLength)` | Windows paths under `C:\Shakilla\` map case-insensitively. `OPEN_EXISTING` + `GENERIC_READ` opens read-only initramfs files; `CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/`TRUNCATE_EXISTING` + `GENERIC_WRITE` create/open files in the per-process writable in-memory filesystem (`OPEN_EXISTING` never resolves writable files). Write access requires `FILE_SHARE_READ`; missing read+write access returns `STATUS_ACCESS_DENIED`. |
| `0x0C` | `NtQueryInformationFile` | `(Handle, IoStatusBlock*, Buffer*, Length, FileInformationClass)` | Supports `FileStandardInformation` (class 5) and `FilePositionInformation` (class 4) for initramfs and writable files. Other classes return `STATUS_INVALID_INFO_CLASS`. |
| `0x0D` | `NtYieldExecution` | `()` | Gives another Ready thread the CPU; returns immediately when the current thread is the only runnable one. |
| `0x0E` | `NtTls` | `(Operation, Slot, ValueOrOutPointer)` | Custom per-thread TLS slots, capped at 256 per process. `TLS_ALLOC` grows the slot table for every thread and writes the new slot; `TLS_FREE`, `TLS_SET_VALUE` and `TLS_GET_VALUE` operate on the calling thread's values. `kernel32.dll` exposes the real `TlsAlloc`/`TlsFree`/`TlsSetValue`/`TlsGetValue` signatures. |
| `0x0F` | `NtCreateEvent` | `(EventHandle*, ManualReset, InitialState)` | Creates a process-local synchronization event. `kernel32.dll` exposes `CreateEventA`/`CreateEventW`. |
| `0x10` | `NtSetEvent` | `(EventHandle)` | Signals the event and wakes every thread blocked on it; an auto-reset event is consumed on signal even with no waiter (deviation D4a — waiters woken observe it signaled before the reset). |
| `0x11` | `NtResetEvent` | `(EventHandle)` | Clears the event state. |
| `0x12` | `NtResumeThread` | `(ThreadHandle)` | Moves a `Suspended` thread to `Ready` and returns the previous suspend count (`0` or `1`, deviation D7). Thread handles carry `(pid, tid)`, so a parent can resume a suspended child's main thread through the handle it received from `NtCreateProcess` (TASK-06). Non-thread, stale or exited-thread handles return `STATUS_INVALID_HANDLE`. Exercised by the test sample (`RESUME_THREAD_OK`) and the lifecycle checks. |
| `0x13` | `NtWaitForMultipleObjects` | `(Handles*, Count, WaitAll, TimeoutPtr)` | Waits on 1..=64 thread, event or process handles; `WaitAll` waits for all, otherwise for any one. Returns `WAIT_OBJECT_0 + index` of the first satisfied handle (or `WAIT_OBJECT_0` when `WaitAll`); timeout semantics follow K2. Every handle is resolved to a stable target at block time, and `sched::wake::wake_waiters` re-evaluates every blocked waiter system-wide after signals/thread exits/process exits (K1 fixed), covering child process/thread handles in mixed sets (TASK-06). Wrong-kind, stale or invalid handles return `STATUS_INVALID_HANDLE`; close-during-wait wakes the waiter with `STATUS_INVALID_HANDLE` (D10). Verified end-to-end (`WAIT_MULTI_OK`, `wmo_waitall_blocking`, `wmo_waitany_blocking`, `lifecycle_wmo_*`). |
| `0x14` | `NtAddVectoredExceptionHandler` | `(First, Handler)` | Registers a vectored exception handler; returns `STATUS_SUCCESS`. The handler must lie inside a loaded module image (`STATUS_INVALID_PARAMETER` otherwise), and a fault while an exception is already being dispatched is fatal instead of recursive. Not exercised by the automated test suite. |
| `0x15` | `NtRemoveVectoredExceptionHandler` | `(Handler)` | Removes a previously registered vectored exception handler. Not exercised by the automated test suite. |
| `0x16` | `NtExceptionComplete` | `(Disposition)` | Called by the VEH trampoline after a handler returns; `EXCEPTION_CONTINUE_EXECUTION` resumes the faulting instruction, `EXCEPTION_CONTINUE_SEARCH` tries the next handler. Not exercised by the automated test suite. |
| `0x17` | `NtCreateProcess` | `(ProcessHandle*, ImagePath, Flags, ProcessId*, ThreadHandle*)` | Loads the initramfs `.exe` named by `ImagePath` (NUL-terminated UTF-16, ≤260 units incl. NUL, ASCII only, optional `\??\`/`\\?\`, drive `X:\` and `SHAKILLA/` prefixes, `/` or `\`, case-insensitive, must end in `.exe`, rejects empty/`.`/`..` components and extra colons; NULL selects `Apps/child.exe`; malformed → `STATUS_INVALID_PARAMETER`, missing → `STATUS_OBJECT_NAME_NOT_FOUND`) into a new address space and creates its main thread (TID 1) as `Ready` or `Suspended`; only `CREATE_PROCESS_SUSPENDED` is accepted. Output pointers are validated before any allocation; at most 64 processes exist. Both the process handle and the optional thread handle (naming `(child_pid, 1)`) are generation-tagged entries in the caller's handle table, usable to poll, wait, resume and terminate the child (TASK-06). Any failure after allocation destroys the address space and removes both handles; the process is published in the table only after all output writes succeed. Exercised by `conform:spawn_*`, `lifecycle_image_*`, `lifecycle_suspended_*`, `lifecycle_terminate_*`, `lifecycle_wmo_*` and `lifecycle_spawn_cycle_*`. |
| `0x18` | `NtTerminateProcessEx` | `(ProcessHandle, ExitStatus)` | Terminates a process by handle; the handle must resolve to a process in the caller's own handle table (thread/event/file/registry/stale/unknown → `STATUS_INVALID_HANDLE`; already-exited target → `STATUS_SUCCESS`). Records the exit status, marks every target thread Exited and wakes waiters system-wide via `sched::wake::wake_waiters`; terminating the current process uses the same release path as `NtTerminateProcess(CURRENT_PROCESS)` (K3). Target resources are reclaimed by `syscalls::reap` after the next scheduler CR3 switch. `ntdll.dll` exports the stub; exercised through `kernel32!TerminateProcess` by `conform:lifecycle_terminate_*`. |
| `0x19` | `NtQueryDirectoryFile` | `(FileHandle, ..., Buffer, Length, FileInformationClass, ...)` | Enumerates the files of the per-process writable in-memory filesystem; only `FileNamesInformation` (class 9) and writable file handles are supported. Not exercised by the automated test suite. |
| `0x1A` | `NtCreateKey` | `(KeyHandle*, Access, ObjectAttributes, ...)` | Creates or opens a key in the per-process in-memory registry; the handle is the only output (the contract has no IOSB) and the `UNICODE_STRING` buffer is range-validated before reading. Not exercised by the automated test suite. |
| `0x1B` | `NtSetValueKey` | `(KeyHandle, ValueName, ..., Data, DataLength)` | Writes a UTF-16 value into an in-memory registry key; name and data buffers are range-validated and the contract has no IOSB. Not exercised by the automated test suite. |
| `0x1C` | `NtQueryValueKey` | `(KeyHandle, ValueName, Class, Buffer, Length, ResultLength*)` | Reads a value back from an in-memory registry key; the byte count is written to the `PULONG ResultLength` argument. Not exercised by the automated test suite. |
| `0x1D` | `NtSetInformationFile` | `(FileHandle, IoStatusBlock*, FileInformation*, Length, FileInformationClass)` | Supports `FilePositionInformation` (class 4, 8 bytes): sets the absolute read/write byte offset of an opened file handle (seek). All other classes return `STATUS_INVALID_INFO_CLASS`; short buffers return `STATUS_BUFFER_TOO_SMALL`. Not exercised by the automated test suite directly; exercised through `kernel32!SetFilePointer` and the persistence conformance checks (`FS_PERSIST_OK`, `FS_DISK_FULL_OK`). |
| `0x1E` | `NtSetThreadPriority` | `(ThreadHandle, BasePriority)` | Shakilla's simplified native form of `NtSetInformationThread(ThreadPriority)`: sets a thread's base priority in the Windows 0..31 space (clamped) for either `CURRENT_THREAD` or a generation-tagged thread handle in the caller's table. The scheduler selects the highest-priority Ready thread; a lower-priority thread never preempts a higher-priority one. Exercised through `kernel32!SetThreadPriority` by `hello:PRIORITY_OK`. |
|  x1F | NtCreateSocket | (SocketHandleOut*, Family, Type, Protocol) | Creates a process-owned socket handle (AF_INET, SOCK_STREAM/SOCK_DGRAM; protocol 0 or matching TCP/UDP). On success writes the handle to SocketHandleOut and returns STATUS_SUCCESS. Implemented but not covered by the automated QEMU marker suite. |
|  x20 | NtBindSocket | (SocketHandle, Addr, AddrLen) | Binds a socket handle to a local IPv4 port (copies AddrLen bytes from user; 1..=256). No port-conflict check yet. |
|  x21 | NtListenSocket | (SocketHandle, Backlog) | Minimal listen stub: requires bound non-zero local TCP socket; rejects UDP. No accept queue. |
|  x22 | NtConnectSocket | (SocketHandle, Addr, AddrLen) | Stores remote IPv4/port and assigns ephemeral local port if needed. No TCP handshake/state machine yet. |
|  x23 | NtSend | (SocketHandle, Buf, Len, BytesSentOut*) | Sends UDP datagram through the net stack; TCP returns STATUS_NOT_SUPPORTED. On success writes sent byte count to BytesSentOut. |
|  x24 | NtReceive | (SocketHandle, Buf, Len, BytesReceivedOut*) | Non-blocking receive stub: returns STATUS_SUCCESS with 0 bytes (no inbound queue/demux yet). |
|  x25 | NtCloseSocket | (SocketHandle) | Closes a socket handle and its global socket slot. NtClose also accepts socket handles. |

The registry syscalls share one flat, per-process store: case-insensitive
normalized UTF-16 paths mapping to UTF-16 values, bounded to 1024 keys and 256
UTF-16 units per path/value. There is no persistence and no Win32 wrapper.

`crates/abi/src/lib.rs` holds the SSNs (including the socket API `0x1F..0x25`), NTSTATUS values, handle constants and
shared structures; `ntdll.dll` exports a naked syscall stub for every SSN,
including `NtTerminateProcessEx` (`0x18`) since the K-fix batch.

## Filesystem (`fs/`)

Shakilla's filesystem layer separates immutable initramfs reads from writable
storage, with a clear path to persistent block-backed storage.

### Initramfs (`fs/initramfs.rs`)
The embedded initramfs archive (`SHAKFS01` format) is built by `xtask` and
linked into the kernel image. It contains read-only system files
(`System32/ntdll.dll`, `System32/kernel32.dll`, `Apps/*.exe`, `Data/*.txt`).
Names are compared ASCII case-insensitively. Files are exposed as
`&'static [u8]` borrows into the kernel's static image — no per-file
allocation. Paths under `C:\Shakilla\` map to initramfs entries.

### Writable in-memory filesystem (`fs/writable.rs`)
A per-process `WritableFs` stores files as `Vec<u8>` on the kernel heap,
keyed by normalized uppercase path (forward slashes, relative to
`C:\Shakilla\`). Limits: 64 MiB per file, 4096 files. Create dispositions
(`CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/`TRUNCATE_EXISTING`) consult the
initramfs namespace first and never shadow it. Handles honor exactly the
requested access. Nothing persists across reboot — this is per-process
scratch space, also used by the UVC frame consumer.

### Persistent block volume (`fs/volume.rs`, `drivers/block.rs`)
TASK-07 adds a block-device abstraction (`BlockDevice` trait: 512-byte
sector read/write) with a provisional ATA PIO adapter
(`drivers/block.rs`, polled, LBA28, primary channel master). A FAT12/16
volume with VFAT Long File Name support (`fs/fat/`) can be mounted on the
block device. The volume is owned by the boot process (PID 1); child
processes see `None`. If no disk is present at boot, the kernel continues
without persistent storage rather than panicking — the in-memory writable
filesystem remains available.

Volume writes propagate block errors as NTSTATUS:
`BlockError::NotReady` → `STATUS_DISK_FULL`; `DeviceError`/`Timeout`/
`OutOfRange`/`DataError` → `STATUS_IO_ERROR`.

### Seek (`NtSetInformationFile`, SSN `0x1D`)
`FilePositionInformation` (class 4, 8-byte absolute offset) sets the
handle's read/write offset for initramfs, in-memory and volume files.
Exposed to Win32 as `kernel32!SetFilePointer` (FILE_BEGIN / FILE_CURRENT /
FILE_END). All other information classes return
`STATUS_INVALID_INFO_CLASS`.

## Scheduler and threads (`sched/`)

- One process runs one or more user threads. Each thread owns a user stack, a
  TEB and a saved `SyscallFrame` user context.
- The scheduler is preemptive: a thread yields when it blocks, exits, calls
  `NtYieldExecution`, when its 3-tick quantum expires at a syscall boundary, or
  when the 100 Hz timer interrupt (IRQ0) arrives while it runs in ring 3 and
  another thread of the same process is ready. Timer preemption is never taken
  from kernel mode: a kernel-mode interrupt may hold scheduler locks or be in
  the middle of a syscall. Interrupts are disabled inside the IRQ handler, so
  the preemption path cannot race with syscall dispatch.
- Policy is priority-aware round robin: threads carry a Windows-style base
  priority (0..31, default 8) set through `NtSetThreadPriority`, the highest
  priority ready thread always wins, and equal priorities rotate. A
  lower-priority thread never preempts a higher-priority one; there is no
  aging or priority boost yet, so strict priority can starve low priorities.
- A process runs on at most one CPU at a time (`ProcessState.owner`): the
  cross-CPU scheduler paths only take processes nobody else owns. SMP
  parallelism therefore comes from different processes; threads of one
  process are time-sliced on a single CPU. TASK-16 Phase E measures
  intra-process speedup of about 1.0 on `--smp 2`; changing the ownership
  policy belongs to TASK-13.
- Context switches copy the selected thread's saved frame into the current
  `SyscallFrame`; the syscall entry stub then restores it and executes `SYSRET`.
  `set_next_user_gs` prepares `GS_BASE`/`KERNEL_GS_BASE` so the epilogue
  `swapgs` installs the new thread's TEB for user mode. A timer preemption
  instead returns through the interrupt stub's `IRETQ`: the handler rewrites
  the saved `InterruptFrame` with the scheduled thread's context and writes the
  TEB directly (the IRQ path has no `swapgs`).
- A syscall that switches to another thread resumes it through `IRETQ`
  (`arch::smp::resume_user_frame`), not `SYSRET`: `SYSRET` takes RIP from RCX
  and RFLAGS from R11, which would overwrite an asynchronously preempted
  thread's saved RCX/R11. A syscall that keeps running the calling thread
  still returns through `SYSRET`.
- x87/SSE state is per thread: every context switch runs `FXSAVE` on the
  outgoing thread and `FXRSTOR` on the incoming one (eager switching; CR0.TS
  is never set, so there is no lazy `#NM` ownership protocol). New threads
  start from the architectural defaults (x87 CW `0x037F`, MXCSR `0x1F80`).
  The kernel itself is soft-float and must not execute SSE while user state is
  live, since interrupt entry deliberately does not save the registers again.
  XSAVE/AVX stays disabled (`CR4.OSXSAVE` clear) until the per-thread area is
  XSAVE-sized; the CPU capability layer already refuses to report AVX without
  that OS state. `FPU_OK` verifies MXCSR and x87 CW isolation across
  concurrent threads, including on `--smp N`.
- New threads enter through `ntdll!RtlUserThreadStartThunk`, which moves the
  parameter from `R10` into `RCX` and jumps to the start address in `R8`
  (`SYSRET` clobbers `RCX` with the user RIP). When the thread function
  returns, `ntdll!RtlUserThreadStart` forwards the `EAX` result to
  `NtExitThread`.
- `Sleep` and timed waits block the calling thread with a deadline-only
  `WaitObject` and let another Ready thread or process run. `WaitForSingleObject`
  on a thread handle is woken when that thread exits; on an event handle when it
  is signaled; on a process handle when all the target's threads exit.
- Wait targets are resolved at block time to stable identities
  (`Process(pid)`, `Thread{pid, tid}`, `Event{pid, handle}`); `sched::wake::wake_waiters`
  scans every blocked thread in every process after an event signal, thread exit
  or process exit. `wake::evaluate` first decides which waits are satisfied
  immutably (single- or multi-object, `WaitAll`/`WaitAny`, returning
  `WAIT_OBJECT_0` or `WAIT_OBJECT_0 + first index`), then `wake_waiters` moves
  those threads to Ready and stores the resume status in their saved frames.
  `block` only marks the thread Blocked; the dispatcher's `schedule` call may
  switch to another process, so a cross-process wait never ends the run while
  another process has work (K1/K3/TASK-06).
- Process and thread handle lifecycles (TASK-06): handles are generation-tagged
  slots in a process-local table; closing a handle advances the slot generation
  and wakes same-process waiters created from it with `STATUS_INVALID_HANDLE`
  (deviation D10). `NtCreateProcess` installs the child process handle and
  main-thread handle in the caller's table, so suspended children can be resumed
  and process/thread handles take part in multi-object waits. The scheduler
  switches CR3 between processes; `syscalls::reap::finish_syscall` releases an
  exited non-current process's address space (`memory/teardown.rs`), modules,
  allocations and handles, then drops the zombie table entry once no handle or
  blocked wait target still names its PID.

## CPU capability discovery (`arch/cpu/`)

- Every logical CPU probes itself with CPUID during bring-up (the BSP in
  `kernel_main`, each AP in `smp::ap_entry`) and publishes the result into its
  own write-once slot. Queries are lock-free: the owner stores with Release and
  readers load with Acquire; `CpuInfo` is `Copy`, so readers get a snapshot.
- `arch/cpu/probe` decodes vendor, family/model/stepping, feature bits
  (leaves 1, 7 and 0x80000001), package topology (leaf 0x1F/0xB, AMD
  0x80000008/0x8000001E, CPUID.1 fallback) and cache geometry (leaf 4,
  AMD 0x8000001D or legacy 0x80000005/6).
- Feature bits mean "safe to use now": AVX/AVX2/AVX-512F are only reported
  when CPUID.1:ECX.OSXSAVE is set and XCR0 enables the required state.
  `XGETBV` is never executed otherwise, and `arch::cpu::has` returns false for
  a CPU that has not reported, keeping scalar fallbacks authoritative.
- The registry exposes `topology`, `core_of` and `siblings_of` for the
  scheduler (TASK-13) and the parallel compute runtime (TASK-20). Core ids are
  system-wide (derived from the APIC id), not package-relative, so cores in
  different packages never collide.
- `xtask test` requires `CPU_INFO_OK` and, with `--smp N`, a `[cpuN]` block
  for every started AP.

## Performance measurement (`perf/clock/`)

- TASK-17 Phase A provides the monotonic clock used for kernel performance
  measurements. `perf::clock::init` runs on the bootstrap processor right
  after the IDT and PIT are programmed and before the heap and SMP start; a
  second call returns the published metadata.
- The primary source is the ordered TSC (`lfence; rdtsc`), checked with
  `CPUID.1:EDX[4]` and calibrated over 64 PIT ticks using the exact PIT
  divisor ratio (`1_193_182 / 11_931` Hz). `CPUID.80000007H:EDX[8]` is
  recorded when reported; selection relies on 64 monotonic reads and an
  8-tick coherence check against PIT ticks (5% tolerance).
- If TSC is absent or a check fails, the clock falls back to the 100 Hz PIT
  tick counter at 10 ms resolution and reports sub-tick support as
  unavailable. Every boot also runs a forced PIT-fallback self-test without
  replacing the active clock. Active and forced-fallback runs log `[clock]`
  metadata and require `CLOCK_OK` and `CLOCK_FALLBACK_OK`; `CLOCK_FAIL`
  rejects the run.
- The measurement contract, metric schema version 1, counter/overflow
  semantics, known precision limits and privilege boundary are specified in
  [performance.md](../internal/subsystems/performance.md). Telemetry counters
  and the trace ring (Phase B) provide per-CPU and global snapshot with bounded
  ring capacity (256) and explicit dropped-event accounting; they are disabled
  by default with measured overhead. The benchmark runner (Phase B-D) provides
  warm-up, 100 timed samples, min/median/mean/p95/p99/variance/throughput and
  build metadata (commit, profile, tool, timestamp) in JSON output. All phases
  require QEMU exit code 33 and markers `CLOCK_OK`, `CLOCK_FALLBACK_OK`,
  `TELEMETRY_OK`, `TRACE_OK`, `BENCH_SELFTEST_OK`, `META_OK`, `BENCH_FRAMEWORK_OK`.

## PE loader (`loader/`)

- The allocation-free `shakilla-pe` crate (`crates/pe/`) parses DOS/COFF/optional
  headers and exposes section headers and data directories as slices read on
  demand from the original image bytes. The kernel depends on it because the
  loader must not copy or allocate the section table before user mode starts.
- `loader/pe.rs` wraps `shakilla-pe` and enforces the kernel policy: PE32+
  x86_64 only (`0x8664`, optional magic `0x20B`), section alignment `0x1000`,
  file alignment 1..`0x10000`, `SizeOfImage` up to 256 MiB, at most 96
  sections. Structural validation (section raw-data ranges inside the file,
  virtual spans inside `SizeOfImage`, optional-header/directory consistency)
  lives in `shakilla-pe`; the kernel adds the section-overlap check after its
  96-section cap, rejects writable+executable (RWX) sections for W^X, and
  rejects images advertising unsupported capability directories (see the
  directory matrix below).
- `mod.rs::load_image` chooses the preferred `ImageBase` when it is page
  aligned, inside the user range and free; otherwise it searches
  `0x1_0000_0000..0x3_0000_0000` at 64 KiB steps. Loading away from the
  preferred base requires a base-relocation directory.
- `map.rs` reserves every image page (temporarily writable), copies headers
  (up to `SizeOfHeaders`) and raw section data into the new address space,
  then applies per-page protections from section characteristics:
  `IMAGE_SCN_MEM_EXECUTE` (`0x2000_0000`) controls executable,
  `IMAGE_SCN_MEM_WRITE` (`0x8000_0000`) controls writable. Headers and pages
  not covered by a section default to user read-only, non-executable. W^X is
  enforced at two levels (TASK-04): RWX sections are rejected at parse time,
  and the final protection step fails the load if any page ends up both
  writable and executable (covers cross-section page merges).
- Data-directory support matrix (TASK-04): the loader implements export (0),
  import (1), base-relocation (5) and TLS (9). Images advertising a non-empty
  load-configuration (10), bound-import (11), delay-import (13) or .NET
  CLI-header (14) directory are rejected before any mapping happens; the
  remaining directories (resource, exception, certificate, debug,
  architecture, global-ptr, IAT, reserved) are ignored. All four shipped
  images carry zero entries for the rejected directories (llvm-readobj
  evidence, TASK-03/04 relocation dumps). The threat model and invariant list
  live in `docs/internal/processing/task-04-pe-loader-threat-model.md`.
- `reloc.rs` supports `IMAGE_REL_BASED_ABSOLUTE`, `HIGHLOW` and `DIR64`. Other
  relocation types fail loading.
- `exports.rs`/`imports.rs` resolve imports by hint/name or by ordinal (bit 63
  of the thunk) using the export directory of already loaded modules, matched
  case-insensitively by base file name. Forwarded exports are rejected. Import
  patching and relocation writes use the direct-map write path, so read-only
  image pages can still be fixed up before user mode starts.
- Load order is fixed in `process.rs`: `ntdll.dll`, `kernel32.dll`, then
  `Apps/hello.exe`. There is no on-demand DLL loading, no API sets, no KnownDLLs,
  no SEH/unwind registration, no resources or manifests.
- TLS callbacks: `loader/tls.rs` collects the callback arrays from the TLS
  directories of all loaded modules and chains them before the entry point.
  The chain runs on both entry paths: the boot path (`process.rs`, `IRETQ`)
  and the `NtCreateProcess` child path (`processes.rs`, frame restore via
  `SYSRET`). Because `SYSRET` clobbers `RCX` with the user RIP, the kernel
  enters the chain through ntdll's `RtlTlsStartThunk`, which rebuilds the
  Windows callback contract (RCX = DllHandle, RDX = reason, R8 = Reserved)
  from the SYSRET-surviving registers R10/R9. Verified end-to-end
  (TASK-04 phase 3, closes K4): `Apps/tls_fixture.exe` is a hand-built image
  (generated deterministically by `xtask/src/tls_fixture/`, self-validated
  with `shakilla-pe`) carrying a two-callback TLS directory; the fixture
  checks the chain order, the callback registers and its own RIP-relative
  addressing, and prints `TLS_CALLBACK_OK` (or a failure marker:
  `TLS_CALLBACK_FAIL`, `TLS_CALLBACK_BAD_ORDER`, `TLS_CALLBACK_LEA_TRUNC`,
  `TLS_CALLBACK_LEA_BAD`), a required serial marker. The compiler-built images still carry no TLS
  directory (MinGW `-nostdlib` emits none, `TLSTableRVA: 0x0`), which is why
  the fixture is hand-built.
- Native `ntdll.dll` and `kernel32.dll` are built at their preferred bases
  (`0x180000000`, `0x180200000`). Verified relocation directories (llvm-readobj,
  TASK-03 evidence): `ntdll.dll`, `kernel32.dll` and `Apps/child.exe` carry no
  base-relocation table and are loadable only at their preferred bases;
  `Apps/hello.exe` (`0x140000000`) carries a one-block table. All four images
  load at their preferred bases in the fixed boot order; none carries a TLS
  directory. The TLS fixture (`Apps/tls_fixture.exe`, generated per build)
  uses the preferred base `0x180000000` that deliberately collides with
  `ntdll.dll`, forcing the loader's fallback search window and the DIR64
  base-relocation application on every test run; the conformance suite
  spawns it.

## Windows process environment (`win/environment.rs`)

Before ring 3 the kernel maps and fills:

- User stack at `0x5000_0000`, 1 MiB, `PAGE_READWRITE | NX`; initial RSP is
  `STACK_TOP - 8` (so RSP % 16 == 8 at the entry point) with a zero return
  address slot.
- TEB at `0x6000_0000`: `NT_TIB.StackBase` (+0x08), `StackLimit` (+0x10),
  `Self` (+0x30); `ClientId.UniqueProcess` (+0x40) and `UniqueThread` (+0x48)
  set to 1; `ProcessEnvironmentBlock` (+0x60) pointing to the PEB;
  `LastErrorValue` (+0x68) is read/written directly by `kernel32` through
  `gs:[0x68]`.
- PEB at `0x6000_1000`: `ImageBaseAddress` (+0x10) = loaded EXE base,
  `ProcessParameters` (+0x20) = `0x6000_2000`.
- `RTL_USER_PROCESS_PARAMETERS` at `0x6000_2000`: standard handles at
  +0x20/+0x28/+0x30 (`0x100`, `0x101`, `0x102`), `DllPath` (+0x50),
  `ImagePathName` (+0x60), `CommandLine` (+0x70). The `CommandLine.Buffer` is
  at +0x78 and contains `"hello.exe"`; `ImagePathName` contains
  `"C:\\Shakilla\\Apps\\hello.exe"`.
- UTF-16 strings (NUL-terminated) in the arena `0x6000_3000..0x6000_5000`.

The baseline smoke-test boot starts with process PID 1 and its initial
thread TID 1. Child processes created through `NtCreateProcess` get a stable
PID from `NEXT_PID`, the same environment layout with their own TEB/PEB (TEB
`ClientId.UniqueProcess` and `.UniqueThread` set to the child PID and 1) and
their main thread starts Ready or Suspended. The kernel also contains
thread-creation and scheduler paths for
additional user threads; the scheduler preempts ring-3 execution on the timer
interrupt and rotates threads of the running process (the `PREEMPT_OK` sample
proves a CPU-bound thread is preempted without any syscall). The documented
QEMU test configuration defaults to one virtual CPU; `xtask test --smp 2`
(and `--smp 4`) boots the additional CPUs through a real-mode trampoline
(verified by the `smp` IPI self-test). Application processors run user
threads in parallel with the bootstrap processor: a global run queue is
serialized by the process-table lock, each CPU tracks its own current
process, and a process is owned by at most one CPU at a time. The BSP timer
drives AP preemption through a fixed IPI, and idle CPUs park until the next
interrupt. The scheduler counters printed at exit (`[sched] cpuN
dispatches=... preemptions=...`) show the per-CPU work distribution. x87/SSE state is saved per thread with `FXSAVE`/`FXRSTOR` on every
context switch; AVX and wider state is tracked in
[TASK-16](../internal/in-progress/TASK-16-cpu-feature-cache-simd-multicore-acceleration.md),
while multi-core scheduling is tracked in
[TASK-13](../internal/in-progress/TASK-13-preemptive-scheduler-and-smp-foundation.md).

## Build pipeline (`xtask`)

`cargo run -p xtask -- build` performs:

1. `cargo build -p ntdll -p kernel32 --target x86_64-pc-windows-msvc
   --release --target-dir target/userland` producing `ntdll.dll` and
   `kernel32.dll` from the workspace members `crates/wincompat/ntdll` and
   `crates/wincompat/kernel32` (Rust `no_std` cdylibs; `ntdll` performs the
   actual syscall instructions, `kernel32` imports it with `raw-dylib`; crate
   builds pass `/BASE` via their `build.rs`).
2. `dlltool` generates `target/userland/samples/libkernel32.a` from
   `crates/wincompat/kernel32/kernel32.def`; MinGW `gcc` compiles
   `userland/samples/hello.c`, `conformance.c`, `conformance_fs.c`,
   `conformance_proc.c` and `conformance_mem.c` into
   `hello.exe` (`--image-base,0x140000000`) and `userland/samples/child.c`
   into `child.exe` (`--image-base,0x150000000`), both with
   `--subsystem,console`, `--entry,entry`, `--dynamicbase`, `-nostdlib`.
   The conformance sources form the TASK-03 compatibility test suite
   (`CONFORM_ALL_OK` / `CONFORM_FAIL <name>` markers); `conformance_proc.c`
   adds the TASK-06 lifecycle checks (`LIFECYCLE_OK`) and `conformance_mem.c`
   adds the TASK-10 memory stress checks (`MEM_STRESS_OK`).
3. `xtask` writes `target/initramfs.img` with `SHAKFS01` and six entries:
   `System32/ntdll.dll`, `System32/kernel32.dll`, `Apps/hello.exe`,
   `Apps/child.exe`, `Apps/tls_fixture.exe` (generated by
   `xtask/src/tls_fixture/`, not compiled by gcc) and `Data/sample.txt`.
4. `cargo build -p shakilla-kernel --target x86_64-unknown-none` embeds the
   archive via `kernel/build.rs`.
5. `bootloader` creates `target/images/debug/shakilla-bios.img` and
   `shakilla-uefi.img`.

The QEMU runner (`xtask/src/qemu/mod.rs`, with `native.rs`, `wsl.rs` and
`stdin.rs`) executes
`qemu-system-x86_64 -m 256M -smp 1 -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04`
with `-display none`, COM1 serial to a log file and COM2 attached as the
`charstdin` TCP chardev socket on both execution paths. The socket port is
`45458` by default and overridable with `SHAKILLA_STDIN_PORT`. The stdin
injector polls the serial log for the guest's `STDIN_READY` marker, connects
to the chardev socket, sends the test byte and waits for the `STDIN_OK`
acknowledgement — every wait is bounded by the QEMU deadline. Before the COM2
byte is released, the injector also sends `sendkey h` over the QEMU HMP
monitor (TCP port `45459`, overridable with `SHAKILLA_MONITOR_PORT`) and waits
for `XHCI_HID_INPUT_OK`, which is printed only when the xHCI HID interrupt-IN
completion path decodes a non-empty boot keyboard report. If no native
QEMU is found, it writes a bash script under `target/`, translates paths to
`/mnt/<drive>/...`, copies the image to `/tmp/shakilla-boot.img` inside WSL
(direct boot from drvfs failed) and runs QEMU there; the serial log and QEMU
exit code are echoed back through the WSL stdout. QEMU is killed when the
deadline passes so the socket port is released. Both paths leave
`target/serial.log` and `target/qemu-stderr.log` behind as failure artifacts.

Kernel dependencies: `bootloader_api` (boot ABI/BootInfo), `linked_list_allocator`
(heap), `spin` (locks), `shakilla-abi` (shared syscall constants/structs).

## Planned subsystems (not yet implemented)

The following subsystems are specified in internal task documents but have no
kernel or userland implementation yet. They are listed here so the public
architecture stays aligned with the roadmap; none are claimed as working.

### Multi-storage drivers (NVMe + SATA/AHCI, TASK-15 / TASK-18)

Planned block-device drivers:

- **NVMe (M.2 NVMe)**: NVM Express 1.x controller driver over PCI (base class
  `0x01`, subclass `0x08`, programming interface `0x02`). One controller per
  device, with its own queue pairs and MSI-X vectors. Polled-mode admin and I/O
  submission/completion is the initial target; MSI-X interrupts are a later
  addition. M.2 form factor recorded in the device support matrix.
- **AHCI/SATA (M.2 SATA)**: SATA/AHCI controller driver over PCI. Command list
  ordering (distinct from NVMe queue identifiers). M.2 form factor recorded in
  the device support matrix.
- **Multi-storage topology**: Each storage controller is detected and
  enumerated independently via PCI configuration space. Per-device IRQ/MSI-X
  vectors, DMA buffers and queue pairs are maintained separately; requests from
  different controllers are not merged unless a driver explicitly supports
  cross-device merge with correct completion tracking and ordering.
- **Boot-device selection**: When two storage devices are present (default: one
  M.2 NVMe + one M.2 SATA/AHCI), the bootloader menu (UEFI/BIOS) enumerates all
  detected storage devices and lets the user choose the boot target. The
  non-selected device remains available for user data.
- **Partition policy (mandatory)**:
  - Single storage device → exactly one partition spanning the usable disk area.
    The build/installer must refuse, not silently add, a second partition.
  - Two storage devices → one partition per device (NVMe and SATA/AHCI separate,
    never spanned). The non-selected device keeps its own one-partition layout.

### Power management: sleep, lock, restart (TASK-15 / TASK-24 / TASK-25 / TASK-49)

Planned power-state control:

- **ACPI power-state discovery**: Parse ACPI tables (FADT, DSMT) to discover
  supported sleep states (S1, S3, S4/S5) and the reset register for restart.
- **Driver suspend/resume**: Every driver gets `suspend` and `resume` hooks in
  the lifecycle contract; drivers must quiesce on sleep and restore on wake,
  with timeout and failure-path tests.
- **System sleep (tidur)**: Save CPU/context state, flush storage caches, put
  devices into low-power states, enter the selected ACPI sleep state, and resume
  on wake event (keyboard, timer, power button).
- **Workstation lock (kunci)**: Lock screen on Win+L / idle timeout; session
  lock that requires re-authentication to unlock. Lock does not sleep or restart
  the system (handled by TASK-24).
- **Restart (restart)**: Flush all dirty pages, then invoke the ACPI reset
  register or PCI reset for a clean reboot. Restart time is measured separately
  from cold boot (TASK-49).
- Hibernation (S4 disk sleep) is a separate scope from S3 sleep and is not part
  of the initial sleep support.

### Monitoring & control dashboard (TASK-39 / TASK-43)

Planned monitoring and control UI:

- **Hardware monitoring**: Real-time CPU usage (per-core), GPU usage/temperature/voltage, fan speed (RPM), temperature monitoring, memory usage with compression stats, disk I/O activity, network bandwidth visualization, historical data graphs.
- **Security health**: Antivirus/antimalware status, firewall status, security patch level, integrity measurement status, chassis intrusion detection, TPM presence/status, secure boot status, unexpected hardware removal alerts.
- **Performance control**: User-selectable performance modes (Balanced, High Performance, Eco).
- **Health control**: Manual health scan trigger, health report generation, health alert thresholds.
- **Logging dashboard**: Unified system log viewer with filtering/search, performance metrics with live graphs, log export (CSV/JSON), log retention and rotation, real-time log streaming.
- Security-relevant hardware events are reported through the monitoring dashboard.

### Time, date and calendar (TASK-25 / TASK-33 / TASK-17)

Planned time services:

- **RTC / wall-clock**: Read and write the real-time clock; battery-backed persistence.
- **Time zone**: Time-zone database support; UTC↔local conversion following Windows FILETIME/SYSTEMTIME semantics.
- **World clock**: Multiple time zones supported; current date/time can be aligned to a reference source.
- **Time sync**: NTP or manual time set.
- **Date & Time preferences**: Set date/time, time zone, world clock, auto-sync (NTP/manual), 12/24-hour format — exposed through System Preferences (TASK-33).
- **Telemetry alignment**: Benchmark and telemetry results record current date/time and configured time zone (TASK-17).

### Default apps: WinRust Notepad/TXT editor (TASK-22)

Planned default application:

- **WinRust** role expanded to **Shell + Notepad/TXT editor**: Plain text (`.txt`) file creation, viewing, and editing (Notepad equivalent), alongside the taskbar, start menu, file explorer, task manager and disk cleanup.
- Sub-task **TASK-22g**: Integrate WinRust Notepad/TXT editor as the default `.txt` file handler.
- All default apps remain optional at installation time and uninstallable afterwards; auto-update is user-toggleable.

