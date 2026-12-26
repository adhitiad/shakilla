# Repo audit — 2026-12-26 (final)

Scope: whole repo at working tree (dirty: 29 files modified vs `0f7d5d6`).
Method: map first (README, build/test config, deps, entry points), then four
complete deep-read passes: full syscall surface (20 files), memory+PE loader,
arch/sched/SMP, and drivers/net/usb/fs/xtask/wincompat. Cross-verified: the
socket-register, stale-index and volume-size findings were each found
independently by two passes.

**What this repo does:** Shakilla is a from-scratch x86_64 OS in Rust with a
Windows-compatible userland (real PE32+ exes, `ntdll`/`kernel32` DLLs, NT-style
syscalls). It boots under QEMU (BIOS/UEFI), runs a test suite that checks serial
markers and QEMU exit code 33.

**Load assumed:** one guest, one user run. CI boots `-smp 1` only; SMP is
claimed in docs but not exercised by CI (finding 7). A handful of processes and
threads. Not a many-user server.

Findings are numbered across all groups so you can say "fix 2 and 5". The
normal audit cap is 20; this file keeps every verified item because it is a
work checklist (60 findings: 15 Must, 27 Should, 18 Nice).

Confidence note: these areas were read and verified **correct**, no work needed
— syscall entry/exit asm (stack alignment, pop order, FMASK), IDT/GDT/TSS
encodings, demand-zero page-fault path, AP startup trampoline, the wake/block
two-phase design (no lost wakeup), handle table, and the syscall files
`memory.rs`, `waits.rs`, `threads.rs`, `process.rs`, `image.rs`, `registry.rs`,
`user.rs`, `thread_setup.rs`, `time.rs`, `directory.rs` (pointer/length/handle
validation, checked arithmetic, rollback on failure paths; no user-reachable
panic found).

---

## Must fix

- [x] **1. Socket syscalls dereference raw user pointers in ring 0 — full privilege escalation, kernel-memory leak, and DoS** (`kernel/src/syscalls/socket.rs`, `kernel/src/net/socket.rs:62,126`) — FIXED: replaced `from_raw_parts` with `user::check_range` + `read_bytes`/`write_bytes` staging through kernel buffer; all socket handlers take `&mut ProcessState`.
  - **What this is:** `bind`/`connect`/`send`/`receive` build `core::slice::from_raw_parts(addr_ptr/buf_ptr, len)` straight from user-controlled registers and hand it to `net::socket`, which indexes `addr[6]`, `addr[7]`, `buf[..]` in kernel context. The `// SAFETY` comments claim validation happens "in the memory management layer" — there is no `user::check_range` anywhere in this path.
  - **Problem:** (a) Pass a kernel virtual address as `buf_ptr` to `NtReceive` (the kernel is mapped in every address space) → ring 0 copies received bytes into arbitrary kernel memory = **full privilege escalation from ring 3**. (b) `send` with a kernel-half address → kernel memory is DMA-s out via virtio-net: info leak to the peer. (c) Unmapped user address → ring-0 #PF → fatal QEMU exit (DoS). Breaks the project's own hard rule ("the kernel must never trust user pointers").
  - **Fix:** Give the handlers `&mut ProcessState`, validate with `user::check_range`, copy into a kernel-owned buffer before calling the net layer — exactly like every other syscall file.
  - **If we skip it:** One buggy or malicious program writes kernel memory anywhere, reads kernel memory onto the wire, or panics the guest.

- [x] **2. Every socket syscall reads the wrong registers** (`kernel/src/syscalls/socket.rs:24-31`) — FIXED: `arg1: frame.r10, arg2: frame.rdx, arg3: frame.r8, arg4: frame.r9`.
  - **What this is:** `SyscallArgs::from_frame` pulls arguments from `rdx, r8, r9, r11`; the comment claims "RCX is SSN, R10 is clobbered".
  - **Problem:** Both claims are backwards. In this kernel's ABI (`crates/abi/src/lib.rs:14`, `arch/syscall.rs:5`) and Windows x64, RAX holds the SSN and R10 holds arg1 — every other handler reads `frame.r10/rdx/r8/r9` (`io.rs:32`, `files.rs:67-70`, `threads.rs:26-29`), and the ntdll stub does `mov r10, rcx`. Concrete: `kernel32!socket(AF_INET=2, SOCK_STREAM=1, 0)` → ntdll moves af→r10, type→rdx, proto→r8; the kernel reads `family=rdx=1` → `STATUS_INVALID_PARAMETER`, so **no valid socket can ever be created**. `bind(socket,name,len)` reads `socket=name_ptr` (truncated to i32), `addr=name_len` (an integer used as a pointer), `addr_len=r9` (undefined). Green CI hides it because `NETWORK_TEST_OK` comes from the boot self-test and `network_test.exe` is never launched (finding 42).
  - **Fix:** `arg1: frame.r10, arg2: frame.rdx, arg3: frame.r8, arg4: frame.r9`; drop the bogus `r11` arg4; fix the comment.
  - **If we skip it:** The whole socket API is dead while the suite says green.

- [x] **3. FAT12 odd-cluster writes corrupt the chain on disk** (`kernel/src/fs/fat/table.rs:38-44`) — FIXED: `raw & 0x000F | (value & 0xFFF) << 4`; added `fs/fat/selftest.rs` + `FAT12_SELFTEST_OK` marker; `FAT_MULTICLUSTER_OK` conformance test passes (4 KiB round-trip byte-exact).
  - **What this is:** FAT12 stores two 12-bit entries per 3 bytes; the odd entry sits in the high half.
  - **Problem:** `new_raw = (raw & 0x0FFF) | ((value << 4) & 0xF000)` — the keep-mask should be `0x000F` (the low nibble belongs to the *even* neighbor) and the value mask `0xFFF0`. Writing next-cluster `0x123` to an odd cluster stores the old entry's low 8 bits plus only bits 8-11 of the value: the chain is corrupted. The 1.44 MiB FAT12 test disk exercises this on every multi-cluster write; tests pass only because they never verify written contents.
  - **Fix:** `new_raw = (raw & 0x000F) | ((value & 0x0FFF) << 4)`, plus a test that writes a multi-cluster file, reads it back, compares bytes.
  - **If we skip it:** Every multi-cluster file on a FAT12 disk is silently corrupted; other OSes see garbage.

- [x] **4. VEH state is per-process: a second thread faulting during a dispatch kills the run — reachable on one CPU** — FIXED: VEH dispatch state (`exception_context`, `current_veh_index`, `veh_stack_ptr`, `veh_pointers_va`) moved from `ProcessState` to `Thread` (`kernel/src/sched/thread.rs`); `exceptions.rs` now uses `state.threads[state.current]` for all VEH state, so a preempted thread's in-flight dispatch cannot be mistaken for re-entrancy by another thread's fault. `SavedUserContext` moved from `syscalls/mod.rs` to `sched/thread.rs` to avoid circular imports.
  - **What this is:** `dispatch_user_exception_inner` bails with `false` when `state.exception_context.is_some()` (anti-livelock guard), and `interrupts.rs:442` turns that `false` into a fatal dump.
  - **Problem:** One CPU, one process with threads A+B, VEH registered. A faults → `exception_context=Some`, frame rewritten to the handler, `iretq`. Timer tick: quantum expires, B is ready → `rotate` saves A *mid-dispatch* (the handler has not called `NtExceptionComplete` yet) and loads B. B faults → the guard sees A's context → `false` → "USER EXCEPTION" dump → exit 35 (a CI `FAILURE_MARKER`). The guard cannot tell "same thread recursing" from "another thread faulting". This also covers the cross-thread `NtExceptionComplete` context-steal (same root cause: per-process VEH state).
  - **Fix:** Move `exception_context`/`current_veh_index`/`veh_stack_ptr`/`veh_pointers_va` onto `Thread`, or record the dispatching thread id and only treat faults from *that* thread as recursive.
  - **If we skip it:** Any two threads of one process faulting within one dispatch window end the run; VEH is unusable in multithreaded programs.

- [x] **5. The VEH return trampoline is broken on first use** — FIXED: trampoline page mapped without `PAGE_NX` (`PAGE_USER | PAGE_WRITABLE` to write, then `PAGE_USER` read-only+executable); trampoline bytes are `mov r10, rax; mov al, 0x16; syscall; ret` — copies handler's disposition (in RAX) to R10 (arg2), loads SSN 0x16 (`NtExceptionComplete`) into RAX, then syscalls. (`kernel/src/process.rs:171-193`)
  - **What this is:** A faulting handler's `ret` lands on a fixed user page at `0xFFF0_0000` containing `syscall; ret` (`0F 05 C3`); the trampoline should call `NtExceptionComplete` with the disposition.
  - **Problem:** (a) The page is mapped/re-protected `PAGE_USER | PAGE_NX` — the comment says "read-only + executable" but `PAGE_NX` (bit 63) means *no-execute*, so the fetch faults. (b) The trampoline never loads a syscall number: RAX on entry holds the handler's return value (disposition 0/1/other), but the syscall entry reads the SSN from RAX. Disposition 0 executes as SSN 0 (`NtTerminateProcess`), 1 as SSN 1 (`NtReadFile`) — never `NtExceptionComplete` (0x16). Either way the run dies with `USER EXCEPTION` + exit 35. Marked "Implemented" in `docs/public/api-reference.md:100-102` but "Not exercised"; no shipped sample registers a VEH.
  - **Fix:** Map/protect without `PAGE_NX`; make the trampoline bytes set the SSN and move the disposition into R10 (`B0 16` + move RAX→R10 + `0F 05 C3`). Add the conformance test the docs ask for (with finding 4's fix, on a second thread).
  - **If we skip it:** The first VEH user kills the run; the feature stays dead while docs say "Implemented".

- [x] **6. Reaping shifts process indices without fixing other CPUs' `CURRENT_PROCESS`; two paths index it unguarded** (`kernel/src/syscalls/reap.rs:84-104`, `kernel/src/syscalls/mod.rs:174,245,249,455`, `kernel/src/syscalls/preempt.rs:113,119`) — confirmed independently by two audit passes — FIXED: `fixup_process_indices(reaped)` in `mod.rs:231-243` decrements every `CURRENT_PROCESS[cpu]` slot `> reaped`; called from `reap.rs:106` after each `processes.remove(index)`.
  - **What this is:** Each CPU remembers its running process as a *table index* in `CURRENT_PROCESS[cpu]`. `finish_syscall` (every syscall, every CPU) `remove()`s reapable zombies and adjusts only the calling CPU's index.
  - **Problem:** Concrete (2 CPUs): processes P0..P5 exist, CPU0 runs P0 (slot 0), CPU1 runs P5 (slot 5). P0 runs a syscall that reaps a zombie at index 2 → P5 shifts to index 4, table length 5 → CPU1's next syscall loads `CURRENT_PROCESS[1]=5` → `processes[5]` is out of bounds → **index panic (kernel halt)**, or with a longer table: no panic but silent corruption — CPU1 validates pointers/handles against the *wrong* process's address space while its CR3 still holds the old one, and writes `frame.rax` into the wrong thread. `rotate_locked` runs the same unchecked index from timer/IPI context. `with_current_process` uses safe `.get_mut(idx)` — the hot paths are the inconsistent ones.
  - **Fix:** In the removal loop, decrement every `CURRENT_PROCESS[cpu]` slot `> index` (the static array is reachable via `super::CURRENT_PROCESS`), or store stable PIDs per CPU and resolve at use; also bounds-check `current_idx` in `dispatch`.
  - **If we skip it:** Under SMP with 3+ processes: kernel panic or a syscall running against the wrong process state.

- [x] **7. xAPIC MMIO fallback routes every AP-side APIC access to the BSP's LAPIC — SMP is broken on QEMU's default CPU** (`kernel/src/arch/apic.rs`, `kernel/src/arch/smp.rs`) — FIXED: per-CPU `APICS` array instead of single `BSP_APIC`; `init_ap(cpu, madt_base)` stores per-CPU APIC; `eoi()`/`send_raw()` use `APICS[current_cpu()]`; `id()` reads hardware directly. CI updated to test `--smp 2`.
  - **What this is:** There is one global `BSP_APIC: Mutex<Option<LocalApic>>`. APs run `init_ap` which enables *their own* APIC but **discards** the result (`smp.rs:336` → `apic.rs:121-123`).
  - **Problem:** On a CPU without x2APIC (CPUID.1:ECX[21]) — QEMU's default `-machine pc` with no `-cpu` (qemu64 baseline) — `id()` reads the *BSP's* MMIO ID and `eoi()` writes the *BSP's* EOI. Case: AP1 takes the first reschedule IPI (0x40): `ap_ipi` → `current_cpu()` → reads BSP APIC ID → `cpu=0` → `IPI_COUNT[0]++` (selftest prints "cpu1 ipi timeout"; `xtask test --smp 2` bails on the missing marker); `eoi()` clears the *BSP's* ISR while AP1's own ISR bit for 0x40 stays set → all later IPIs to AP1 pend forever → **AP1 never wakes again** (idle AP halts permanently; a ring-3 thread on AP1 is never preempted → infinite user loop = hard lockup). Worse: if AP1 was in ring 3, `rotate_interrupted(0, frame)` saves AP1's frame into the *BSP's* current thread, stores `CURRENT_PROCESS[0]`, and points AP1's `KERNEL_GS_BASE` at the BSP per-CPU area. The x2APIC path works only by accident (MSRs are per-CPU even through the shared struct). Note: `docs/internal/subsystems/scheduler.md:273-279` claims `-smp 2/4` passes, but CI (`.github/workflows/ci.yml:102`) only runs `-smp 1`, and the default TCG CPU has no x2APIC — that claim can only hold with `-cpu host/max`.
  - **Fix:** Per-CPU `LocalApic` slot (or make `id()`/`eoi()` touch the calling CPU's own MSR/MMIO instead of the global), plus the bounds check in finding 19.
  - **If we skip it:** `-smp > 1` is broken on default QEMU: APs stop responding, ring-3 threads on APs are never preempted, and the docs claim it works.

- [x] **8. `kprintln!` inside an IRQ handler can self-deadlock on the SERIAL mutex** — FIXED: `write_bytes` now uses `try_lock` instead of `lock`, so an ISR that fires while the serial lock is held by the interrupted context silently skips printing instead of spinning forever (`kernel/src/console.rs:62-73`).
  - **What this is:** `write_bytes` holds `SERIAL.lock()` across the UART THR busy-wait (~87 µs/byte at 115200, milliseconds per line). The unhandled-IRQ path (`interrupts.rs:405`) and the fatal-dump path (447-470) print *from the ISR*.
  - **Problem:** Any CPU is inside `kprintln` — e.g. `finish_syscall`'s `print_vm_snapshot("reap", …)` runs under the process lock on *every* process exit — when an unclaimed IRQ line fires on that same CPU (a driver unmasks a line whose handler returns `false`, or a shared INTx) → ISR calls `kprintln` → `SERIAL.lock()` is held by the interrupted context on this CPU → `spin::Mutex` is not reentrant → **ISR spins forever, TICKS freezes, whole system hangs**.
  - **Fix:** Never print from ISR context (count unhandled IRQs, report at the next syscall boundary), or make the console ISR-safe (per-CPU buffer + `try_lock` drain).
  - **If we skip it:** A single stray IRQ during any kernel print hangs the entire machine with no diagnostic.

- [x] **9. `bind()` reads the port from the wrong offset** — FIXED: `bind` now reads `addr[2..4]` for `sin_port`, matching `connect` (`kernel/src/net/socket.rs:136-139`).
  - **What this is:** `sockaddr_in` is `sin_family[0..2]`, `sin_port[2..4]` (network order), `sin_addr[4..8]`.
  - **Problem:** `bind` parses the port from `addr[6..8]` — the last two bytes of `sin_addr`. `connect` (line 186) correctly uses `addr[2..4]`, so the two disagree. Case: an app binds `sin_port=0x1027`, `sin_addr=127.0.0.1` → the kernel extracts port `from_be(0x0001) = 1`; the socket lands on port 1 no matter what the app asked.
  - **Fix:** Read `addr[2..4]` in `bind`, same as `connect`. One line.
  - **If we skip it:** Every bind silently listens on a port derived from the IP address; connections never arrive.

- [ ] **10. UDP checksum is written over the destination port** (`kernel/src/net/udp.rs:160-163`, dead twin at `126-129`)
  - **What this is:** The UDP header is `src_port[0..2]`, `dst_port[2..4]`, `length[4..6]`, `checksum[6..8]`.
  - **Problem:** `send_raw` (the live path used by `socket::send`) writes the checksum into `datagram[2]`/`datagram[3]` — the dst_port field. Every datagram this OS sends leaves with a corrupted destination port and checksum 0. The dead `send()` writes `datagram[3..5]`, splitting dst_port/length — also wrong.
  - **Fix:** Write to `datagram[6..8]` in both places.
  - **If we skip it:** All outgoing UDP is discarded by any real peer.

- [x] **11. UVC descriptor parse hangs the boot on a zero-length descriptor** (`kernel/src/usb/uvc_parse.rs:49,92,100,108,161,218,229,249`) — FIXED: `if b_length == 0 { break; }` at the top of both parse loops before any offset arithmetic.
  - **What this is:** The class-descriptor walk advances with `*offset += b_length` inside `while *offset + 3 < buf.len()`.
  - **Problem:** No branch checks `b_length > 0`. A device whose config descriptor contains a `0x24` descriptor (VC_HEADER / VC_INPUT_TERMINAL / VC_OUTPUT_TERMINAL / VS_INPUT_HEADER / VS_FORMAT_*) with `bLength = 0` makes the offset never advance — the loop re-reads the same descriptor forever. Runs at boot from `usb_enumerate_devices()` (`main.rs:85`) with interrupts disabled via `uvc_start_stream`: a hostile USB device hangs the boot permanently.
  - **Fix:** `if b_length == 0 { break; }` (or return Err) before each `*offset += b_length` in the two parse loops.
  - **If we skip it:** One malicious camera/keyboard stops the machine before boot finishes, with no watchdog.

- [x] **12. USB config descriptor with `wTotalLength ≤ 5` panics the boot** (`kernel/src/usb/usb_device.rs:268-295`, `kernel/src/usb/xhci/enumerate.rs:155,167`) — FIXED: reject `config_desc_len < 9` before indexing `buf[5]` in both places.
  - **What this is:** The full config descriptor is fetched into `vec![0; config_desc_len]` from the device's `wTotalLength` (u16); only `> 4096` is rejected.
  - **Problem:** `full_config_buf[5]` is indexed unconditionally (line 295; same in xHCI `config[5]`). A device answering GET_DESCRIPTOR(config) with `wTotalLength = 0` (or ≤ 5) and a successful empty data stage panics with slice-out-of-bounds → `KERNEL PANIC`, boot dead.
  - **Fix:** Reject `config_desc_len < 9` (header size) in both places.
  - **If we skip it:** A lying device kills the boot with a panic instead of being skipped.

- [ ] **13. FAT write panics when `sectors_per_cluster > 8`** (`kernel/src/fs/volume.rs:171-180`, `kernel/src/fs/fat/bpb.rs:46-49`)
  - **What this is:** `Volume::write` builds one cluster into a fixed `cluster_buf = [0u8; 4096]`, copying `sectors_per_cluster` 512-byte sectors into it.
  - **Problem:** `parse_bpb` only rejects `sectors_per_cluster == 0`. A disk image with `sectors_per_cluster = 9..=255` plus any file write panics (slice range out of range) → kernel panic. Disk contents are semi-trusted input.
  - **Fix:** Validate `sectors_per_cluster <= 8` in `parse_bpb` (one line), or size the buffer from geometry.
  - **If we skip it:** A disk formatted elsewhere panics the kernel on first write instead of refusing the volume.

- [ ] **14. FAT cluster-chain cycle exhausts memory** (`kernel/src/fs/fat/file.rs:21-36`)
  - **What this is:** `read_file` follows the FAT cluster chain until `file_size` bytes are read.
  - **Problem:** No cycle detection, no bound beyond `file_size`. A directory entry with `file_size = 0xFFFFF000`, `first_cluster = 2`, FAT[2]=3, FAT[3]=2 makes the loop run ~8 million sector reads while appending to `data` until the heap is exhausted (OOM). Reachable from `NtReadFile` on any opened file (`syscalls/io.rs:242`).
  - **Fix:** Cap iterations at `cluster_count + 2` and error out (or track visited clusters in a bounded set).
  - **If we skip it:** A corrupted or malicious disk image OOMs the kernel on a plain read.

- [x] **15. `volume_files` grows without bound from two trivial user paths** (`kernel/src/syscalls/io.rs:363-386`, `kernel/src/syscalls/files.rs:153-162,285-293`) — FIXED: `volume_files` is now `Vec<Option<OpenFile>>`; `allocate_volume_slot` reuses freed `None` slots; `close_handle` sets `volume_files[index] = None` for Volume-backed handles; 64-cycle churn test passes (`check_volume_slot_reuse`).
  - **What this is:** Every `NtCreateFile` on a persistent volume pushes an `OpenFile` onto `state.volume_files`. `NtClose` removes only the handle-table slot.
  - **Problem:** Two leaks. (a) **Close path:** `close_handle` never pops the `volume_files` entry for a `FileBacking::Volume(index)` handle — a plain `CreateFile`+`CloseFile` loop grows `volume_files` by one entry per iteration, unbounded, no handle exhaustion needed. (b) **Failure path:** when `ht::allocate` returns `None` (table full at `MAX_HANDLES = 16K`), `create_file` returns `STATUS_NO_MEMORY` without popping the entry it just pushed. The in-memory branch is safe (files reused by name, comment at files.rs:227-228); both volume paths forgot the same rollback.
  - **Fix:** On close of a Volume-backed handle, pop/free the `volume_files[index]` entry (or reference-count); move the create `push` after a successful `allocate` (or `pop` on the `None` path).
  - **If we skip it:** A trivial loop in any process exhausts kernel memory; the guest dies.

---

## Should fix

- [ ] **16. `shutdown()`/`restart()` will zero the running kernel and MMIO the moment they get wired** (`kernel/src/memory/frame.rs:397-424`, `kernel/src/power.rs:36-73,175-205`)
  - **What this is:** `clear_allocated_frames` zero-writes every frame with `bits=1`, then runs `invd`. `power.rs` calls it from `shutdown()` (S5) and `restart()`, both `#[allow(dead_code)]` today, wired by a TASK-15 follow-up.
  - **Problem:** `bits=1` includes *reserved* frames (below 1 MiB, MMIO holes, kernel image, heap) because the loop never checks `bm.usable`. When wired, `shutdown()` zeroes its own text/data through the direct map (guaranteed fault before `SLP_EN`) and writes zeros to LAPIC/ACPI/VGA MMIO (can hang). `invd` on real hardware discards dirty caches without writeback — data loss on the clean-shutdown path. Dormant now: SHOULD today, MUST at wiring time.
  - **Fix:** Skip `usable == 0` frames, exclude the kernel image and live page tables; use `wbinvd` (or drop the cache instruction).
  - **If we skip it:** The power button corrupts the running kernel instead of shutting down; silent cache-data loss on real hardware.

- [x] **17. `BSP_APIC` mutex held across the ICR-pending spin and taken from ISR context — latent self-deadlock** — FIXED by finding 7's per-CPU APIC split: `BSP_APIC` no longer exists; `APICS` is per-CPU so `eoi()`/`send_raw()` lock only this CPU's APIC, eliminating cross-CPU and self-deadlock.
  - **What this is:** `send_raw` holds the lock while spinning on ICR-delivery-pending; `eoi()` (taken from the MSI ISR via `dispatch_dynamic`) and the every-tick `broadcast_reschedule` also take it.
  - **Problem:** An MSI (vector 0x50+) lands on the BSP exactly while the BSP is inside `send_raw` → `dispatch_dynamic` → `eoi` → `BSP_APIC.lock()` → held by the interrupted context → ISR spins forever. Window is tiny but unbounded under load; same lock-discipline class as finding 8.
  - **Fix:** The per-CPU APIC split (finding 7) removes cross-CPU contention; for self-deadlock use `try_lock`+skip in ISR paths or never hold the lock across the pending spin.
  - **If we skip it:** A rare MSI-timing window hangs the BSP with interrupts effectively dead.

- [ ] **18. Retry-SIPI after AP-start timeout can reset a live AP and double-count `AP_ONLINE`** (`kernel/src/arch/smp.rs:34,134-147,337,170-172`)
  - **What this is:** `AP_START_TIMEOUT_TICKS=3` (30 ms); on timeout the BSP sends a second STARTUP IPI.
  - **Problem:** Loaded TCG host, AP1 takes 32 ms: BSP times out at 30 ms, fires SIPI #2; SIPI #1 completes at 32 ms → `ap_entry` → `AP_ONLINE=1` → idle; SIPI #2 arrives → AP resets mid-idle → re-runs trampoline → `ap_entry` again → **`AP_ONLINE=2` for one AP** → `online_cpus()=3` with 2 real CPUs → "[smp] 3 cpu(s) online" ≠ expected → `xtask test` bails; broadcast range and `ipi_selftest` skewed too.
  - **Fix:** Only re-send if the AP never reached long mode (per-slot "entered" flag), or make `ap_entry` idempotent with a per-slot CAS instead of a counter.
  - **If we skip it:** Under host load, SMP boot intermittently reports the wrong CPU count and fails the test for the wrong reason.

- [ ] **19. `current_cpu()` indexes `CPU_OF_APIC[256]` with an unchecked raw APIC ID** (`kernel/src/arch/apic.rs:192,204-209`; contrast `register_cpu` at 196-200 which bound-checks)
  - **What this is:** `id()` returns the raw 32-bit APIC ID register; x2APIC IDs above 255 are legal.
  - **Problem:** Firmware/QEMU topology reporting APIC ID ≥ 256 → first `ap_ipi`/`with_current_process` on that CPU → **OOB index → panic in ISR context** → KERNEL PANIC → exit 35.
  - **Fix:** `if id < 256 { … } else { 0 }` in `current_cpu` (or widen the table).
  - **If we skip it:** One unusual topology panics the kernel from an interrupt.

- [ ] **20. A failed AP slot silently starves all later AP slots of IPIs** (`kernel/src/arch/smp.rs:127,148-153,192-199`)
  - **What this is:** `CPU_APIC_IDS[slot]` is stored *before* the start attempt and kept on failure; `broadcast_reschedule` iterates `take(online_cpus()).skip(1)` where `online_cpus()` counts only *successful* APs, but slots are dense.
  - **Problem:** `-smp 3`, slot 1 fails, slot 2 succeeds → `AP_ONLINE=1` → `online_cpus()=2` → broadcast covers slot {1} only → **the live AP in slot 2 never receives a reschedule IPI, never wakes from `hlt`, never runs anything**; `ipi_selftest` tests the dead slot (timeout) and skips slot 2 entirely.
  - **Fix:** Iterate all `MAX_CPUS` slots skipping `u32::MAX` instead of `take(online_cpus())`.
  - **If we skip it:** One failed AP start silently disables every AP after it.

- [ ] **21. `find_free` reports a false "no memory" for limits not a multiple of 64 frames** (`kernel/src/memory/frame.rs:222-244`)
  - **What this is:** Round-robin frame scan for `alloc_frame_below` (DMA buffers of address-limited devices).
  - **Problem:** When the first free bit in the boundary word is ≥ `max_frame`, line 236-238 does `return None` — aborting the whole scan even though other words hold free frames below the limit, and `next_word` is not advanced, so the failure repeats forever. Case: `max_frame = 73`, free frame at 10 (word 0) and 75 (word 1), scan starts at word 1 → bit 75 ≥ 73 → `None`, permanently.
  - **Fix:** `continue` instead of `return None` at line 237. One word.
  - **If we skip it:** A device with a non-aligned DMA limit gets spurious allocation failures that never recover.

- [ ] **22. `preempt` flag latched before the handler runs — long syscalls miss the documented boundary rotation** (`kernel/src/syscalls/mod.rs:251-254,412`, `kernel/src/syscalls/io.rs:307-342`)
  - **What this is:** `should_preempt` is computed before the SSN handler; only `has_other_ready` is re-checked after.
  - **Problem:** `read_stdin` holds the caller (and the process lock) in its `sti;hlt` loop for up to 1000 ticks (10 s); the 3-tick quantum expires long before the syscall returns, but `preempt` was latched `false` at entry → no rotation at the boundary, violating the "quantum expires at a syscall boundary" contract (`sched/mod.rs:22-24`). Fairness then depends entirely on the 100 Hz timer, which itself skips rotation when `try_lock` fails.
  - **Fix:** Recompute `quantum_expired` after the handler, like `has_other_ready`.
  - **If we skip it:** A thread doing a long blocking syscall monopolizes the CPU; other threads starve until the timer happens to win the lock race.

- [ ] **23. `dispatch_dynamic` calls a handler copied out from under the lock; `free_vector` can race teardown** (`kernel/src/arch/vector.rs:54-62`, `kernel/src/drivers/nvme/driver.rs:87-114`)
  - **What this is:** The handler `fn()` is copied under `HANDLERS.lock()` and called after release.
  - **Problem:** NVMe teardown calls `free_vector` while an MSI for that vector is in flight → the copied handler still runs against a reset/freed controller → all-ones MMIO reads → spurious timeout paths. Bounded, but a real race.
  - **Fix:** Mask/quiesce the device before `free_vector`, or have the handler re-validate its slot.
  - **If we skip it:** Device removal/reset can trigger phantom timeouts and error paths.

- [ ] **24. `NtSetEvent` on an auto-reset event wakes *all* waiters, not one** (`kernel/src/syscalls/events.rs:78-88`, `kernel/src/sched/wake.rs:125-154`)
  - **What this is:** `wake_waiters` evaluates every blocked thread independently against the process table.
  - **Problem:** Two threads parked on the same auto-reset event both observe `Signaled` and both resume with `STATUS_SUCCESS`; the event is then cleared once. Windows auto-reset semantics release exactly one waiter. Concrete: T1 and T2 both `WaitForSingleObject(autoEvent)`; `SetEvent` → both proceed, each believing it owns the single signaled resource.
  - **Fix:** In the auto-reset signal path, wake a single waiter (or consume the signal atomically per wakeup).
  - **If we skip it:** Two threads both "own" the resource; the invariant the event protects is broken in user code.

- [ ] **25. An unhandled user exception terminates the entire run, not the process — contradicting its own docstring** (`kernel/src/syscalls/exceptions.rs:168,215-223`, `kernel/src/arch/interrupts.rs:446-472`)
  - **What this is:** The docstring says "unhandled → terminate process", but both the `EXCEPTION_CONTINUE_SEARCH`-exhausted branch (line 217) and the default branch (line 222) call `process::exit_process(1)`, which prints `USER_EXIT_FAILURE` and calls `exit_qemu(FAILURE)` — killing the parent and every sibling. A fault with no VEH registered does the same via the fatal dump in `interrupts.rs`.
  - **Problem:** Parent P creates child C; C faults → the whole QEMU run exits 35 and P never gets to reap C. Any user-mode bug in any app crashes the entire OS run instead of just that process.
  - **Fix:** Route unhandled exceptions through a per-process termination path (mark threads Exited, wake waiters, let `reap`/scheduler decide — the machinery `terminate_current_process` already has) instead of `exit_process`.
  - **If we skip it:** One crashing app takes the whole system down; multi-process isolation is a lie.

- [ ] **26. `ZeroBits` is validated but never applied** (`kernel/src/syscalls/memory.rs:40-42,96-106`)
  - **What this is:** `NtAllocateVirtualMemory` rejects `ZeroBits > 16` and then ignores the value; `vm::reserve` only honours the fixed `ALLOC_GRANULARITY` (64 KiB) for zero-based allocations and uses an explicit `requested_base` as-is (page-aligned only).
  - **Problem:** Windows rounds the base **up** to `2^ZeroBits`. Case: `NtAllocateVirtualMemory(base=0x1000, ZeroBits=16, …)` succeeds with base `0x1000`, which is not 64 KiB-aligned — breaking any user code that relies on the requested alignment (e.g. large-page or device-buffer alignment assumptions).
  - **Fix:** When `ZeroBits > 0`, round `requested_base` up to `1 << ZeroBits` before reserving (and reject a base that cannot satisfy it).
  - **If we skip it:** Aligned-allocation callers silently get unaligned memory; faults appear far from the cause.

- [ ] **27. TLS callback chain can write past the validated stack page** (`kernel/src/loader/tls.rs:59-72,94-116`)
  - **What this is:** Boot/`NtCreateProcess` builds a TLS callback chain on the new stack; up to 513 entries per module across ~3 modules are allowed.
  - **Problem:** `setup_tls_callbacks` validates only `TLS_CALLBACK_STACK_SIZE` (0x1000 = 512 slots) then writes `callbacks.len()` qwords. Case: 600 total callbacks write ~4.7 KiB — ~700 bytes past the validated region; extra writes succeed silently when the next stack page is committed (overwriting live stack). Source is the trusted initramfs today — robustness until images load from user buffers.
  - **Fix:** `check_range(space, new_rsp, chain.len() * 8, true)` after building the chain, and bound total callbacks to fit one page.
  - **If we skip it:** A PE with many TLS callbacks corrupts the stack at load; the crash surfaces much later.

- [ ] **28. Section protection pages computed for the wrong range when `VirtualAddress` is not page-aligned** (`kernel/src/loader/map.rs:70-81`)
  - **What this is:** The loader marks which section pages get which protection (RW/RX/…).
  - **Problem:** Span is `floor(va/4096) .. +align_up(max(vsize,rawsize))/4096`, but section alignment is never checked. Case: section `va=0x1800, size=0x1000` → only page 1 flagged; bytes at `0x2000-0x27FF` land on default RO+NX, so the first user write faults. Conversely two exact spans sharing one page can trip the W^X gate and reject a valid image.
  - **Fix:** Mark `align_down(va)..align_up(va+span)`; use the same page-rounded spans in `validate_section_overlaps` (`crates/pe/src/loader.rs:309-320`).
  - **If we skip it:** Any non-page-aligned section produces an image that faults on first data write.

- [ ] **29. Import thunk RVAs are not bounded to the image** (`kernel/src/loader/imports.rs:84-137`)
  - **What this is:** The import resolver reads `OriginalFirstThunk`/`FirstThunk` arrays and writes resolved addresses into the IAT at `base + first_thunk`.
  - **Problem:** `name_rva`, both thunk RVAs are raw u32s never checked against `SizeOfImage`; `write_u64` only checks the VA translates, not that it is inside the image. Case: `FirstThunk = 0x4000_0000` with a module mapped 1 GiB away gets up to 512 KiB of addresses written over its pages. Self-corruption only, trusted source today — defense-in-depth until user-buffer loading lands.
  - **Fix:** Reject unless `name_rva`, thunk RVAs and `iat + 8*count` lie within `[0, size_of_image)`.
  - **If we skip it:** A corrupt/future-user PE silently rewrites another module instead of failing to load.

- [ ] **30. Base-relocation directory RVA/size not bounded to the image** (`kernel/src/loader/reloc.rs:13-29,44-55`)
  - **What this is:** The relocation applier reads block headers/entries from `base + directory.virtual_address`.
  - **Problem:** The directory RVA/size are never validated to lie inside the image, so foreign memory (stack, another DLL) is consumed as relocation entries. Writes are bounded to the image by the `target` check, so the outcome is silent corruption from garbage deltas instead of a clean reject.
  - **Fix:** Require `directory.virtual_address + directory.size ≤ size_of_image` and that it lies in a mapped section.
  - **If we skip it:** A corrupt relocation directory patches image pages with values from unrelated memory; the image "loads" and misbehaves.

- [ ] **31. Test contract gap: `STDIN_OK` not required, README and xtask disagree on `STDIN_FAIL`** (`xtask/src/qemu/mod.rs:19-84,103-104`, `README.md:92-93`)
  - **What this is:** The stdin scenario injects a byte over COM2 and expects `STDIN_READY` → `STDIN_OK`; the verdict is the marker check.
  - **Problem:** `STDIN_OK` is waited for (`stdin.rs:109`) but not in `REQUIRED_MARKERS`; `STDIN_FAIL` is deliberately excluded from `FAILURE_MARKERS` while `README.md:93` says it "fails the run". The 2026-12-22 review (`docs/internal/audit/2026-12-22-codebase-review.md:107-109`) flagged this exact gap as the reason an R-01-class regression stayed green; still open.
  - **Fix:** Add `"STDIN_OK"` to `REQUIRED_MARKERS`; make `STDIN_FAIL` fatal when the injector ran, or fix the README.
  - **If we skip it:** The stdin path regresses silently and CI stays green — the same blind spot that hid the last two regressions.

- [ ] **32. `NtQueryInformationFile` reports size 0 for volume-backed files** (`kernel/src/win/handles.rs:195-203`, `kernel/src/syscalls/files.rs:376-382`) — confirmed independently by two audit passes
  - **What this is:** `FileStandardInformation` returns `AllocationSize`/`EndOfFile` from `FileObject::size`.
  - **Problem:** `FileBacking::Volume(_) => 0` ("size resolved via volume_files in callers") — but `query_information_file` never resolves it; it passes `state.writable_fs` and uses the result directly. Case: create a file on the volume, write 100 bytes, query → `EndOfFile = 0`. `GetFileSizeEx` on a disk file always reports 0.
  - **Fix:** For `Volume(index)`, take the size from `state.volume_files[index]` (the `OpenFile` knows its length).
  - **If we skip it:** Apps that size buffers by querying length first see empty files on the persistent volume.

- [ ] **33. UHCI truncates data stages over 2047 bytes** (`kernel/src/usb/uhci_transfer.rs:151-153,286`)
  - **What this is:** `expected_len()` packs `len-1` into the 11-bit UHCI Total Bytes field; `allocate_transfer_memory` allows `data_len` up to 4096.
  - **Problem:** For `data_len = 2500` the hardware is told 452 bytes (`2499 & 0x7FF`): the IN data stage is silently truncated and the rest stays zero. A real UVC camera with a >2 KB config descriptor parses as garbage (bounds checks stop it; the camera just fails).
  - **Fix:** Split >2047-byte stages across chained qTDs, or reject `data_len > 2047` explicitly.
  - **If we skip it:** Large USB transfers silently lose data instead of failing.

- [ ] **34. FAT copy 1 is never written** (`kernel/src/fs/fat/table.rs:26-51`)
  - **What this is:** FAT filesystems store two copies of the FAT table; `num_fats` is parsed.
  - **Problem:** `write_fat_entry` writes only copy 0; copy 1 goes stale on every write. The image is corrupt for any other OS/chkdsk and for a future reader that picks copy 1.
  - **Fix:** Loop `for copy in 0..num_fats`, write at `reserved_sectors + copy*sectors_per_fat*512 + offset`.
  - **If we skip it:** Disks written by Shakilla fail chkdsk and are unusable by other systems.

- [ ] **35. LFN writer off-by-one clobbers the last LFN entry** (`kernel/src/fs/volume.rs:276-296`)
  - **What this is:** Long filenames are written as 32-byte LFN entries above the 8.3 entry.
  - **Problem:** Chunks are written downward starting *at* `slot.1`, but the 8.3 entry is then written at the same `slot.1` (line 288), clobbering the last LFN entry (the one carrying the `0x40` last flag). Any name needing LFN — including every UVC capture `UVC/FRAME_NNNN.BMP` (`uvc_consumer.rs:117-123`) — lands on disk with a malformed/missing LFN sequence.
  - **Fix:** Start LFN writes at `slot.1 - 32` and bounds-check downward.
  - **If we skip it:** Camera frames and any long-named file are written with broken directory entries.

- [ ] **36. Append beyond the chain end orphans all existing clusters** (`kernel/src/fs/volume.rs:151-155`)
  - **What this is:** When a write offset lands past the end of an existing FAT chain, the code allocates a fresh free cluster and *replaces* `file.first_cluster`.
  - **Problem:** All existing clusters are orphaned and prior file content is lost. Currently unreachable via syscalls (offsets advance contiguously from 0), but a corrupted/malicious directory entry (lying `file_size` with a short chain) plus any append triggers it.
  - **Fix:** Walk to the chain end and `write_fat_entry(last, new_cluster)` instead of replacing the head.
  - **If we skip it:** A corrupted directory entry plus one append silently destroys the file's existing data.

- [ ] **37. Volume errors silently fall back to the RAM filesystem; the disk-full test passes through the fallback** (`kernel/src/syscalls/files.rs:192-195,319-320`, `userland/samples/conformance_fs.c:315-347`)
  - **What this is:** `NtCreateFile`/`NtQueryInformationFile` treat every `Volume` error (disk full, bad BPB, I/O error) as "not on the volume" and fall through to in-memory `WritableFs`.
  - **Problem:** `WriteFile` reports success for data that exists only in RAM and is lost at reboot. `check_disk_full` never actually observes disk-full — it passes on `total > 0` from the RAM fallback, so `FS_DISK_FULL_OK` is a false green.
  - **Fix:** When a volume exists, propagate `STATUS_DISK_FULL`/`STATUS_IO_ERROR`; make the conformance test assert the failure status, not just a marker.
  - **If we skip it:** Data loss reported as success; the persistence guarantee the test claims is unverified.

- [x] **38. TCP send throws away the TCP header and reports IO_PENDING on hard errors** (`kernel/src/net/socket.rs:211-224`) — FIXED: TCP sends now return `STATUS_NOT_SUPPORTED` (TCP not implemented); removed dead `tcp::` import; `make_segment_with_data` marked `#[allow(dead_code)]` for future TCP work.
  - **What this is:** The TCP branch builds `tcp::make_segment_with_data` and discards it (`let _ =`), then sends the raw payload as an IP packet with `protocol = TCP` and no TCP header.
  - **Problem:** Any peer RSTs/discards it. Driver errors return `STATUS_IO_PENDING` ("will complete later") although nothing will ever complete. Also `ip::construct_packet` (`ip.rs:160`) truncates `total_length` to u16 for payloads > 65515 (moot only because virtio-net rejects > MTU first).
  - **Fix:** Either implement the header or return a clear "not supported" status; never report IO_PENDING on a hard error.
  - **If we skip it:** TCP "works" in that it returns; nothing on the wire is a valid TCP segment.

- [ ] **39. ATA is always LBA28 — wrong sector on disks over 128 GiB** (`kernel/src/drivers/block.rs:201-206,231-235`)
  - **What this is:** `AtaPio::read_sector/write_sector` address with `0xE0 | (lba >> 24)` into the drive/head register even when `identify` selected LBA48 and `sector_count` came from words 100-103 (up to 2^48).
  - **Problem:** On any disk > 128 GiB, `lba ≥ 2^28` passes the capacity check but wraps into the high drive bits → reads/writes the **wrong sector** silently (data corruption). Test disks are small so it never shows.
  - **Fix:** Issue LBA48 commands, or reject `lba ≥ 2^28` until implemented.
  - **If we skip it:** Silently corrupts data on any large real disk — the worst kind of storage bug.

- [ ] **40. Every syscall runs USB poll + JPEG/BMP/VGA/volume work under the process lock with interrupts disabled** (`kernel/src/syscalls/mod.rs:243-249`)
  - **What this is:** `dispatch` calls `usb_poll()` and `consume_pending()` while holding `lock_processes()`; syscall context has IF cleared (FMASK).
  - **Problem:** `consume_pending` can JPEG-decode a 1 MiB frame, BMP-encode, draw VGA, and write to the FAT volume — and `AtaPio::write_sector` busy-waits per 512-byte sector (`block.rs:257`). With a real camera, one syscall holds the global lock for hundreds of milliseconds, stalling every other CPU's syscalls and losing timer ticks. Not a correctness race (everything is polled; no USB IRQ handler exists), but a system-wide latency hazard by construction.
  - **Fix:** Bound frames consumed per dispatch (e.g. 1) and/or move volume writes out of the lock.
  - **If we skip it:** With a camera attached, the whole system stalls in bursts; looks like "random slowness".

- [ ] **41. `cargo run -p xtask -- test` fails on a clean clone: `target/disk.img` is never created** (`xtask/src/qemu/mod.rs:271-277`, `native.rs:85-95`, `wsl.rs:117-122`)
  - **What this is:** The boot test references `target/disk.img` (the persistent volume); scratch disks get `ensure_scratch_disk`, the persistent disk does not.
  - **Problem:** On a fresh checkout `Volume::init` fails (`process.rs:221-236` continues without storage), `check_persistence`/`check_disk_full` fail, and `FS_PERSIST_OK`/`FS_DISK_FULL_OK` — both in `REQUIRED_MARKERS` — are missing, so the test fails with a confusing "missing markers" message.
  - **Fix:** Create+format `target/disk.img` in `run_test`, or bail with an explicit "run the format step first".
  - **If we skip it:** Every new contributor (and CI on a clean runner) hits a red test whose message points at the wrong place.

- [ ] **42. `NETWORK_TEST_OK` is satisfied by the boot self-test; `network_test.exe` is never launched** (`xtask/src/qemu/mod.rs:73`, `kernel/src/net/mod.rs:94`, `kernel/build.rs:171-193`)
  - **What this is:** The marker comes from the kernel-side network self-test at boot. The userland `network_test.exe` that would exercise the real socket syscalls is built into the initramfs but nothing references it (grep: no kernel call; no userland caller of the socket SSNs either).
  - **Problem:** This is exactly why findings 1, 2, 9 and 10 survive a green suite: the syscall layer they break is never executed by a test. The SSNs are wired into `dispatch` and the ntdll stubs exist, so the path is reachable via a raw `syscall` — it is simply untested.
  - **Fix:** Have the boot flow (or a sample) run `Apps/network_test.exe` and require its marker, or add a kernel-side test that calls the socket handlers through `dispatch`.
  - **If we skip it:** The socket API stays broken while CI says green — the same pattern as the VEH gap (finding 5).

---

## Nice to have

- [ ] **43. Dead code, stale attributes and redundant writes** (grepped whole tree) — `write_cr3` (`arch/mod.rs:190-194`) carries `#[allow(dead_code)]` but is used in 5 places (`smp.rs:211`, `trampoline.rs:226`, `syscalls/mod.rs:417,431`, `preempt.rs:130`) — stale allow, remove it. Genuinely unused but already annotated: `set_kernel_gs` (`syscall.rs:193`), `set_irq_stack`/`poll_keyboard` (`gdt.rs:165,177`), `pause`/`debugcon_byte`/`USER_DS`/`USER_CS` (`mod.rs:215,256,29,33`), `MAX_TRANSFER`+`read_bytes` (`user.rs:19,72`), watchdog `is_lockup`/`last_tick`/`sched_watchdog_status` (`watchdog.rs:41,49`; `sched/mod.rs:416`), `irq.rs` `wait_ticks` (291) and the whole cancel-token API (used only by its own selftest), `input::available`/`read_byte` (`input.rs:179,187`). `PerCpu.user_rsp` (`syscall.rs:29`) is written in `init` but never read — the asm uses `gs:[8]` directly. `LAST_SCANCODE` (`interrupts.rs:52`) is stored by `legacy.rs:147` but never read. Syscall-side redundancy: `processes.rs:165` (`user_rsp` assigned then overwritten at 186), `exceptions.rs:323` and `466` (the user context is saved twice identically), `image.rs:78-81` (the `is_ascii_uppercase` drive-letter check is always true because line 67 already upper-cased the whole string).
- [ ] **44. Unmasked 32-bit register arguments** (`kernel/src/syscalls/files.rs:368`, `directory.rs:24`, `waits.rs:132`) — these take the full 64-bit register where the parameter is a `ULONG`, contrary to the kernel's own TASK-05 masking rule (`stack_arg_u32` exists for exactly this). Mostly benign — `count > 64` and `check_range` overflow checks catch the garbage — but `directory.rs` will page-walk up to ~500 K times for a high-half `r9` before failing. Fix: mask with `as u32 as usize` for consistency.
- [ ] **45. `NtTls` alloc consumes a slot before the output write can fail** (`kernel/src/syscalls/tls.rs:26-37`) — `state.tls_slots += 1` and the per-thread `tls.push(None)` happen before `user::write_u64(argument, …)`; if that write fails the slot is permanently lost (the caller never learns its number, so it can never be freed). The `check_range(write=true)` at line 26 already validated the pointer, so the failure window is near-dead, but the ordering is still wrong. Fix: write the slot number first and only commit `tls_slots`/the vector growth on success (mirror the rollback pattern used in `create_event`).
- [ ] **46. `NtDelayExecution` rejects a NULL interval** (`kernel/src/syscalls/time.rs:50-54`) — `user::read_u64(frame.rdx)` with `rdx == 0` fails `check_range` (page 0 unmapped) → `STATUS_ACCESS_VIOLATION`, whereas Windows treats a NULL interval as an infinite delay. Fix: special-case `frame.rdx == 0` to block indefinitely.
- [ ] **47. Arch duplication** — `interrupt_to_syscall`/`syscall_to_interrupt` (`preempt.rs:26-70`) are two 18-field copies, and `enter_user_frame`'s `InterruptFrame` literal (`smp.rs:255-278`) is a third mapping of the same fields — one `From`/`Into` pair removes ~60 lines and one place to get a field wrong. `DescriptorTablePointer` defined twice (`idt.rs:6-10`, `gdt.rs:27-31`); phys `read_u8/16/32/64` duplicated (`acpi.rs:50-68`, `aml.rs:46-50`); two different `wait_for` helpers (`smp.rs:60`, `drivers/framework/irq.rs:260`).
- [ ] **48. `PerCpu` layout is hard-coded in asm with no compile-time check** (`kernel/src/arch/syscall.rs:22-32` vs `87-135`, `213-221`) — `gs:[0]`, `gs:[8]`, `gs:16` must match field order forever; a reorder or inserted field silently breaks the entry stub and `cpu_index()`. Add `const _: () = assert!(core::mem::size_of::<PerCpu>() == 24);` plus offset asserts.
- [ ] **49. Loader duplication** — `align_up` three times with different overflow behavior (`memory/frame.rs:145` unchecked, `loader/map.rs:19` unchecked, `memory/vm/mod.rs:247` checked); `read_cstr` (`loader/imports.rs:15-28`) and `read_name` (`loader/exports.rs:11-24`) byte-identical; `pe_error_message` (`loader/pe.rs:173-185`) re-encodes `PeError`'s `Display` (`crates/pe/src/error.rs:28-43`). Keep one checked `align_up` and one name reader; delete the rest.
- [ ] **50. Syscall duplication and multi-job functions** — three UTF-16 string readers with subtly different semantics (`files.rs:18-39` NUL-terminated capped at 0x10000, `user.rs:131-140` fixed count no NUL stop, `image.rs:34-54` per-unit check ASCII-only): fold `files.rs`'s local copy into `user::read_wstr` with a NUL-terminating variant. Four path normalizers for the same `C:\Shakilla\` namespace (`files.rs:43-58`, `image.rs:58-100`, `fs/writable.rs:38-53`, `fs/volume.rs:333`). The UNICODE_STRING-from-OBJECT_ATTRIBUTES dance is copy-pasted in `files.rs:100-126` and `registry.rs:105-132,187-204,257-274` — extract `read_user_unicode_string(state, oa_ptr)`. The allocate→set→write_u64(handle_ptr)→rollback block appears five times in `create_file` (~120 lines) — one `install_file_handle` helper. Multi-job functions to split by job (not line count): `mod.rs::dispatch` (~240 lines: USB poll + UVC consume + preempt check + SSN dispatch + status write + schedule + CR3 swap + reap + idle + resume), `files.rs::create_file` (~290 lines), `io.rs::write_file` (console and file paths duplicate arg parsing at 40-52 vs 131-143), `exceptions.rs::dispatch_user_exception_inner` (~175 lines: context save + stack layout + record/context/pointers build + write + frame rewrite — split into builders).
- [ ] **51. `map_leaf` silently overwrites a present entry** (`kernel/src/memory/paging.rs:246`) — mapping an already-present leaf (or demand-zero marker) replaces it without returning or freeing the old frame: the old frame stays allocated forever and prior aliases keep pointing at it. All current callers pre-check, but the function is `pub` with no guard. Fix: return `Err` (or the old `pa`) when present.
- [ ] **52. Loader image-base selection ignores the VMA list** (`kernel/src/loader/mod.rs:79-97`) — preferred-base/fallback choice consults only page tables, never `VmList`, while `vm::search` documents that both views are required. A Reserved-but-unmapped region (e.g. a stack guard) in the fallback window can be chosen; `register_image_region` then hits `Conflict` and process creation fails (self-DoS). Fix: reject candidates overlapping the VMA list, or reserve first.
- [ ] **53. u32 overflow in the export directory check** (`kernel/src/loader/exports.rs:78-79`) — `export_rva + export_size` is u32 arithmetic; `RVA=0xFFFF_FFF0, Size=0x20` wraps (debug panic = halt in no_std; release wraps and defeats the forwarder check). Fix: `u64::from(...)` on both operands.
- [ ] **54. Dead `else` branch in `create_file`** (`kernel/src/syscalls/files.rs:355-357`) — every arm of the `disposition` match either returns or evaluates to `false` (`OPEN_EXISTING => false`); the create-disposition arms always return internally, so `disposition_handled` can never be `true` at line 247 and the `else { STATUS_SUCCESS }` is unreachable. Delete (or restructure so the boolean is meaningful).
- [ ] **55. `temp_test/` at the repo root** — gitignored build logs in the working tree; repo rule 07 says temp files go under `E:\opencode\tmp`. Delete the directory.
- [ ] **56. UHCI/xHCI control transfers leak DMA frames** (`kernel/src/usb/uhci_transfer.rs:428-455`, `kernel/src/usb/xhci/control.rs:131-141`) — 2-3 frames allocated per call, never freed on any path; enumeration leaks ~10 frames per boot (bounded today, exhausts the DMA zone under a re-enumeration loop). Fix: free `mem.{desc,setup,data}_phys` before returning; a counter for the documented xHCI leak is fine too.
- [ ] **57. Dead network RX code carries latent bugs — fix when the RX path lands** — `net/socket.rs:248` negative `len` wraps `copy_len`; `tcp.rs:170` divides by `self.window` (peer zero-window → #DE); `arp.rs:57` `set_reply` swaps MACs after assigning; `ip.rs:121` never cross-checks `total_length` against the buffer; `udp.rs:32-43` pseudo-header sums bytes `<< 24` instead of 16-bit words. All `#[allow(dead_code)]` today; unreachable, but live the day RX is implemented.
- [ ] **58. FAT32 silently misparsed; FAT12 cluster math overflows on huge disks** (`kernel/src/fs/fat/bpb.rs:38-86`, `fat/table.rs:95,101`) — the FAT32 u32 field and signature are ignored, so a FAT32 image reads as FAT12 with `sectors_per_fat = 0` and garbage; docs say FAT12/16-only, but the failure is silent instead of an explicit "not supported". `cluster * 3 / 2` overflows u32 for `cluster > ~1.4e9` (debug panic, release wrap). Fix: explicit FAT32 rejection; `u64` cluster math.
- [ ] **59. `kernel/build.rs` silently embeds an empty initramfs placeholder** (`kernel/build.rs:19-26`) — a bare `cargo build` (not via xtask) produces a bootable image with no apps, and `xtask test --no_build` boots it; markers catch it but the failure is puzzling. Fix: fail the build script when the archive is absent outside `cargo check`.
- [ ] **60. WSL interactive runner: dead code after `exec`, forgeable exit line, wrong port comment, scale notes** — `xtask/src/qemu/wsl.rs:420-426`: the script ends with `exec qemu ...`, so the `sleep 2; sync; cp` lines never run (interactive disk writes are never copied back); `wsl.rs:77-97` trusts a guest-printed `__SHAKILLA_EXIT=` line as the QEMU exit code (harmless for repo-built images, worth a comment). `userland/samples/network_test.c:89-90` and `kernel/src/net/mod.rs:59-60` use `0x1027` commented "9000 in network byte order" — 9000 is `0x2328`; `0x1027` is 4135 in neither order (finding 42 masks it). `gdt::init` zeroes FS/GS selectors on every CPU (`gdt.rs:149-151`): harmless today (64-bit takes FS/GS base from MSRs; `syscall::init` runs after on BSP and AP), but any future GS-dependent code between those calls would break silently. Per-tick O(P×T) scans (`sched/mod.rs:176-184,276-295`; `broadcast_reschedule` pokes every AP every tick, intentional per comment) are fine at `MAX_PROCESSES=64`. One's-complement checksum implemented three times (`net/ip.rs:49`, `net/udp.rs:32`, `net/icmp.rs:65`); `clamp_u8` twice (`uvc_decoder.rs:48`, `jpeg/color.rs:88`). Large dead scaffolding owned by future tasks (net RX side, `net/tcp.rs` state machine + `static mut CONNECTION_TABLE`, `block_io/queue.rs` used only by selftest/bench, `framework/irq.rs:215-309` CancelToken, `usb/uhci.rs::usb_poll` duplicate of `usb_device.rs:442`) — keep one of each; do not mass-delete task-owned scaffolding.

---

## Verdict

The core is healthy — PE parser, paging teardown, frame allocator core, handle
table, syscall entry asm, IDT/GDT, demand-zero path, AP trampoline, the
wake/block design, and most syscall files were verified correct.

Completed fixes (verified green): socket pointer validation + register mapping
(1, 2, 38), FAT12 odd-cluster mask + self-test + multi-cluster conformance test
(3), `volume_files` slot leak on close (15), UVC zero-length descriptor guard
(11), USB config-descriptor undersize guard (12), per-CPU APIC instead of global
BSP_APIC + `--smp 2` CI job (7, 17), TCP-send status fix (25), stale
`CURRENT_PROCESS` index after reap (6) via `fixup_process_indices`, per-thread
VEH dispatch state (4), VEH return trampoline (5), and ISR print self-deadlock
(8) via `try_lock` in `write_bytes`, and `bind()` port offset (9).

Remaining (still broken): process termination semantics, and the remaining
Should/Nice items.

Suggested next order: 10 → the rest of Should → Nice when touching
those files anyway.

Lean: -400..-600 lines possible from findings 43-60 (excluding task-owned
scaffolding: the five `create_file` handle-install blocks ~120 lines, the
three frame-mapping copies ~60 lines, duplicated string/path/checksum helpers),
-0 dependencies.

Not checked: UEFI firmware path internals, `crates/bootloader`, QEMU WSL runner
details beyond the cited lines, benchmarks/perf selftests beyond marker
presence, `docs/internal` task claims vs code (except the 2026-12-22 review and
the scheduler.md SMP claim cross-check in finding 7), USB/JPEG selftest
fixtures, `drivers/framework/{registry,driver,dma,pci_scan,report,selftest}`,
`ahci/{hba,driver}`, `nvme/{driver,registers}`, `virtio/pci`, `audio/driver`,
`display/bootfb`, `block_io/selftest`, `xtask/{bench,tls_fixture}`, and most
userland samples beyond the network/stdin/conformance-fs parts cited. Nothing
was built or booted — this is a read-only audit; every fix below should be
verified with `cargo run -p xtask -- test` (and `--smp 2` once finding 7 is
fixed) per repo rule 05.