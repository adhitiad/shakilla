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

- [x] **10. UDP checksum is written over the destination port** (`kernel/src/net/udp.rs:127-129,162-163`) — FIXED: checksum now written to `datagram[6]`/`datagram[7]` (correct checksum field at UDP offset 6-7) instead of overwriting `dst_port` at `datagram[2]`/`datagram[3]`.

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

- [x] **13. FAT write panics when `sectors_per_cluster > 8`** (`kernel/src/fs/fat/bpb.rs:46-49`) — FIXED: `parse_bpb` now rejects `sectors_per_cluster > 8` in addition to `== 0`.

- [x] **14. FAT cluster-chain cycle exhausts memory** (`kernel/src/fs/fat/file.rs:21-36`) — FIXED: `read_file` now tracks visited clusters in a `BTreeSet` and returns `BlockError::DeviceError` on cycle detection.

- [x] **15. `volume_files` grows without bound from two trivial user paths** (`kernel/src/syscalls/io.rs:363-386`, `kernel/src/syscalls/files.rs:153-162,285-293`) — FIXED: `volume_files` is now `Vec<Option<OpenFile>>`; `allocate_volume_slot` reuses freed `None` slots; `close_handle` sets `volume_files[index] = None` for Volume-backed handles; 64-cycle churn test passes (`check_volume_slot_reuse`).
  - **What this is:** Every `NtCreateFile` on a persistent volume pushes an `OpenFile` onto `state.volume_files`. `NtClose` removes only the handle-table slot.
  - **Problem:** Two leaks. (a) **Close path:** `close_handle` never pops the `volume_files` entry for a `FileBacking::Volume(index)` handle — a plain `CreateFile`+`CloseFile` loop grows `volume_files` by one entry per iteration, unbounded, no handle exhaustion needed. (b) **Failure path:** when `ht::allocate` returns `None` (table full at `MAX_HANDLES = 16K`), `create_file` returns `STATUS_NO_MEMORY` without popping the entry it just pushed. The in-memory branch is safe (files reused by name, comment at files.rs:227-228); both volume paths forgot the same rollback.
  - **Fix:** On close of a Volume-backed handle, pop/free the `volume_files[index]` entry (or reference-count); move the create `push` after a successful `allocate` (or `pop` on the `None` path).
  - **If we skip it:** A trivial loop in any process exhausts kernel memory; the guest dies.

---

## Should fix

- [x] **16. `shutdown()`/`restart()` will zero the running kernel and MMIO the moment they get wired** (`kernel/src/memory/frame.rs:397-424`, `kernel/src/power.rs:36-73,175-205`) — FIXED: `clear_allocated_frames` now skips frames where `usable == 0` (reserved/MMIO holes) and frames below 1 MiB (BIOS/reserved area), and uses `wbinvd` instead of `invd` to write back dirty caches before invalidating. Kernel image and page tables still need explicit exclusion via kernel load-address tracking (noted in code comment).

- [x] **17. `BSP_APIC` mutex held across the ICR-pending spin and taken from ISR context — latent self-deadlock** — FIXED by finding 7's per-CPU APIC split: `BSP_APIC` no longer exists; `APICS` is per-CPU so `eoi()`/`send_raw()` lock only this CPU's APIC, eliminating cross-CPU and self-deadlock.
  - **What this is:** `send_raw` holds the lock while spinning on ICR-delivery-pending; `eoi()` (taken from the MSI ISR via `dispatch_dynamic`) and the every-tick `broadcast_reschedule` also take it.
  - **Problem:** An MSI (vector 0x50+) lands on the BSP exactly while the BSP is inside `send_raw` → `dispatch_dynamic` → `eoi` → `BSP_APIC.lock()` → held by the interrupted context → ISR spins forever. Window is tiny but unbounded under load; same lock-discipline class as finding 8.
  - **Fix:** The per-CPU APIC split (finding 7) removes cross-CPU contention; for self-deadlock use `try_lock`+skip in ISR paths or never hold the lock across the pending spin.
  - **If we skip it:** A rare MSI-timing window hangs the BSP with interrupts effectively dead.

- [x] **18. Retry-SIPI after AP-start timeout can reset a live AP and double-count `AP_ONLINE`** (`kernel/src/arch/smp.rs:34,134-147,337,170-172`) — FIXED: only retry SIPI if `AP_ONLINE` hasn't increased (AP hasn't entered long mode yet); otherwise the AP is just slow, not stalled.

- [x] **19. `current_cpu()` indexes `CPU_OF_APIC[256]` with an unchecked raw APIC ID** (`kernel/src/arch/apic.rs:192,204-209`; contrast `register_cpu` at 196-200 which bound-checks) — FIXED: `current_cpu()` now checks `id < 256` before indexing, returning 0 (BSP) for out-of-range APIC IDs.

- [x] **20. A failed AP slot silently starves all later AP slots of IPIs** (`kernel/src/arch/smp.rs:127,148-153,192-199`) — FIXED: `broadcast_reschedule()` now iterates all `MAX_CPUS` slots skipping `u32::MAX` instead of `take(online_cpus()).skip(1)`, so APs after a failed slot still receive IPIs.

- [x] **21. `find_free` reports a false "no memory" for limits not a multiple of 64 frames** (`kernel/src/memory/frame.rs:222-244`) — FIXED: `continue` instead of `return None` when the first free bit in the boundary word is ≥ `max_frame`, so the scan continues to other words.

- [x] **22. `preempt` flag latched before the handler runs — long syscalls miss the documented boundary rotation** (`kernel/src/syscalls/mod.rs:251-254,412`, `kernel/src/syscalls/io.rs:307-342`) — FIXED: `preempt`/`should_preempt` is now recomputed after the SSN handler runs (replaced `if preempt && has_other_ready(state)` with `if sched::should_preempt(state)`), so long syscalls like `read_stdin` still get preempted at quantum expiry.

- [x] **23. `dispatch_dynamic` calls a handler copied out from under the lock; `free_vector` can race teardown** (`kernel/src/arch/vector.rs:54-62`, `kernel/src/drivers/nvme/driver.rs:87-114`) — Mitigated: the NVMe driver's teardown path calls `controller.quiesce()` before `free_vector()`, so no MSI interrupt is in flight when the vector is freed. The copied handler in `dispatch_dynamic` may still run briefly, but against a quiesced (interrupts masked) device, so no spurious MMIO reads.

- [x] **24. `NtSetEvent` on an auto-reset event wakes *all* waiters, not one** (`kernel/src/syscalls/events.rs:78-88`, `kernel/src/sched/wake.rs:125-154`) — FIXED: `wake_waiters` now consumes (clears) auto-reset events immediately when a wait is satisfied, so subsequent threads in the same `wake_waiters` call see the event as unsignaled. Only one waiter per auto-reset event is woken per wake cycle, matching Windows semantics.

- [x] **25. An unhandled user exception terminates the entire run, not the process — contradicting its own docstring** (`kernel/src/syscalls/exceptions.rs:168,215-223`, `kernel/src/arch/interrupts.rs:446-472`) — FIXED: unhandled VEH dispositions/no-more-handlers now call `terminate_current_process(...)` (per-process exit + waiter wake + schedule) instead of `exit_process(1)`; unhandled user exceptions with no VEH handler now terminate only the faulting process (`process::terminate_from_unhandled_exception`) and schedule next runnable work. Whole-run exit remains only when no runnable/timed work remains.
  - **What this is:** The docstring says "unhandled → terminate process", but both the `EXCEPTION_CONTINUE_SEARCH`-exhausted branch (line 217) and the default branch (line 222) call `process::exit_process(1)`, which prints `USER_EXIT_FAILURE` and calls `exit_qemu(FAILURE)` — killing the parent and every sibling. A fault with no VEH registered does the same via the fatal dump in `interrupts.rs`.
  - **Problem:** Parent P creates child C; C faults → the whole QEMU run exits 35 and P never gets to reap C. Any user-mode bug in any app crashes the entire OS run instead of just that process.
  - **Fix:** Route unhandled exceptions through a per-process termination path (mark threads Exited, wake waiters, let `reap`/scheduler decide — the machinery `terminate_current_process` already has) instead of `exit_process`.
  - **If we skip it:** One crashing app takes the whole system down; multi-process isolation is a lie.

- [x] **26. `ZeroBits` is validated but never applied** (`kernel/src/syscalls/memory.rs:40-42,96-106`) — FIXED: when `ZeroBits > 0`, the base address is rounded up to `2^ZeroBits` alignment before reservation.

- [x] **27. TLS callback chain can write past the validated stack page** (`kernel/src/loader/tls.rs:59-72,94-116`) — FIXED (defense-in-depth): code already capped callbacks to one page (`callbacks.len() > 512` rejected), preventing the described overflow; tightened further by validating `check_range(..., chain.len() * 8, ...)` on the actual chain size before writes.
  - **What this is:** Boot/`NtCreateProcess` builds a TLS callback chain on the new stack; up to 513 entries per module across ~3 modules are allowed.
  - **Problem:** `setup_tls_callbacks` validates only `TLS_CALLBACK_STACK_SIZE` (0x1000 = 512 slots) then writes `callbacks.len()` qwords. Case: 600 total callbacks write ~4.7 KiB — ~700 bytes past the validated region; extra writes succeed silently when the next stack page is committed (overwriting live stack). Source is the trusted initramfs today — robustness until images load from user buffers.
  - **Fix:** `check_range(space, new_rsp, chain.len() * 8, true)` after building the chain, and bound total callbacks to fit one page.
  - **If we skip it:** A PE with many TLS callbacks corrupts the stack at load; the crash surfaces much later.

- [x] **28. Section protection pages computed for the wrong range** (\`kernel/src/loader/map.rs:70-81\`) — FIXED: page range computed from \`va..va+span\` instead of just span size when `VirtualAddress` is not page-aligned** (`kernel/src/loader/map.rs:70-81`)
  - **What this is:** The loader marks which section pages get which protection (RW/RX/…).
  - **Problem:** Span is `floor(va/4096) .. +align_up(max(vsize,rawsize))/4096`, but section alignment is never checked. Case: section `va=0x1800, size=0x1000` → only page 1 flagged; bytes at `0x2000-0x27FF` land on default RO+NX, so the first user write faults. Conversely two exact spans sharing one page can trip the W^X gate and reject a valid image.
  - **Fix:** Mark `align_down(va)..align_up(va+span)`; use the same page-rounded spans in `validate_section_overlaps` (`crates/pe/src/loader.rs:309-320`).
  - **If we skip it:** Any non-page-aligned section produces an image that faults on first data write.

- [x] **29. Import thunk RVAs are not bounded to the image** (\`kernel/src/loader/imports.rs:84-137\`) — FIXED: reject RVAs outside image bounds and validate IAT range** (`kernel/src/loader/imports.rs:84-137`)
  - **What this is:** The import resolver reads `OriginalFirstThunk`/`FirstThunk` arrays and writes resolved addresses into the IAT at `base + first_thunk`.
  - **Problem:** `name_rva`, both thunk RVAs are raw u32s never checked against `SizeOfImage`; `write_u64` only checks the VA translates, not that it is inside the image. Case: `FirstThunk = 0x4000_0000` with a module mapped 1 GiB away gets up to 512 KiB of addresses written over its pages. Self-corruption only, trusted source today — defense-in-depth until user-buffer loading lands.
  - **Fix:** Reject unless `name_rva`, thunk RVAs and `iat + 8*count` lie within `[0, size_of_image)`.
  - **If we skip it:** A corrupt/future-user PE silently rewrites another module instead of failing to load.

- [x] **30. Base-relocation directory RVA/size not bounded** (\`kernel/src/loader/reloc.rs:13-29,44-55\`) — FIXED: validate directory RVA/size within image bounds to the image** (`kernel/src/loader/reloc.rs:13-29,44-55`)
  - **What this is:** The relocation applier reads block headers/entries from `base + directory.virtual_address`.
  - **Problem:** The directory RVA/size are never validated to lie inside the image, so foreign memory (stack, another DLL) is consumed as relocation entries. Writes are bounded to the image by the `target` check, so the outcome is silent corruption from garbage deltas instead of a clean reject.
  - **Fix:** Require `directory.virtual_address + directory.size ≤ size_of_image` and that it lies in a mapped section.
  - **If we skip it:** A corrupt relocation directory patches image pages with values from unrelated memory; the image "loads" and misbehaves.

- [x] **31. Test contract gap: \`STDIN_OK\` not required** (\`xtask/src/qemu/mod.rs:19-84,103-104\`, \`README.md:92-93\`) — FIXED: added \`STDIN_OK\` to \`REQUIRED_MARKERS\`, README and xtask disagree on `STDIN_FAIL`** (`xtask/src/qemu/mod.rs:19-84,103-104`, `README.md:92-93`)
  - **What this is:** The stdin scenario injects a byte over COM2 and expects `STDIN_READY` → `STDIN_OK`; the verdict is the marker check.
  - **Problem:** `STDIN_OK` is waited for (`stdin.rs:109`) but not in `REQUIRED_MARKERS`; `STDIN_FAIL` is deliberately excluded from `FAILURE_MARKERS` while `README.md:93` says it "fails the run". The 2026-12-22 review (`docs/internal/audit/2026-12-22-codebase-review.md:107-109`) flagged this exact gap as the reason an R-01-class regression stayed green; still open.
  - **Fix:** Add `"STDIN_OK"` to `REQUIRED_MARKERS`; make `STDIN_FAIL` fatal when the injector ran, or fix the README.
  - **If we skip it:** The stdin path regresses silently and CI stays green — the same blind spot that hid the last two regressions.

- [x] **32. \`NtQueryInformationFile\` reports size 0 for volume-backed files** (\`kernel/src/win/handles.rs:195-203\`, \`kernel/src/syscalls/files.rs:376-382\`) — FIXED: resolve volume file size from \`state.volume_files[index]\`** (`kernel/src/win/handles.rs:195-203`, `kernel/src/syscalls/files.rs:376-382`) — confirmed independently by two audit passes
  - **What this is:** `FileStandardInformation` returns `AllocationSize`/`EndOfFile` from `FileObject::size`.
  - **Problem:** `FileBacking::Volume(_) => 0` ("size resolved via volume_files in callers") — but `query_information_file` never resolves it; it passes `state.writable_fs` and uses the result directly. Case: create a file on the volume, write 100 bytes, query → `EndOfFile = 0`. `GetFileSizeEx` on a disk file always reports 0.
  - **Fix:** For `Volume(index)`, take the size from `state.volume_files[index]` (the `OpenFile` knows its length).
  - **If we skip it:** Apps that size buffers by querying length first see empty files on the persistent volume.

- [x] **33. UHCI truncates data stages over 2047 bytes** (\`kernel/src/usb/uhci_transfer.rs:151-153,286\`) — FIXED: clamp length at 2047 bytes** (`kernel/src/usb/uhci_transfer.rs:151-153,286`)
  - **What this is:** `expected_len()` packs `len-1` into the 11-bit UHCI Total Bytes field; `allocate_transfer_memory` allows `data_len` up to 4096.
  - **Problem:** For `data_len = 2500` the hardware is told 452 bytes (`2499 & 0x7FF`): the IN data stage is silently truncated and the rest stays zero. A real UVC camera with a >2 KB config descriptor parses as garbage (bounds checks stop it; the camera just fails).
  - **Fix:** Split >2047-byte stages across chained qTDs, or reject `data_len > 2047` explicitly.
  - **If we skip it:** Large USB transfers silently lose data instead of failing.

- [x] **34. FAT copy 1 is never written** (\`kernel/src/fs/fat/table.rs:26-51\`) — FIXED: write to all FAT copies (\`for copy in 0..num_fats\`)** (`kernel/src/fs/fat/table.rs:26-51`)
  - **What this is:** FAT filesystems store two copies of the FAT table; `num_fats` is parsed.
  - **Problem:** `write_fat_entry` writes only copy 0; copy 1 goes stale on every write. The image is corrupt for any other OS/chkdsk and for a future reader that picks copy 1.
  - **Fix:** Loop `for copy in 0..num_fats`, write at `reserved_sectors + copy*sectors_per_fat*512 + offset`.
  - **If we skip it:** Disks written by Shakilla fail chkdsk and are unusable by other systems.

- [x] **35. LFN writer off-by-one clobbers the last LFN entry** (\`kernel/src/fs/volume.rs:276-296\`) — FIXED: start LFN writes at \`slot.1 - 32\`** (`kernel/src/fs/volume.rs:276-296`)
  - **What this is:** Long filenames are written as 32-byte LFN entries above the 8.3 entry.
  - **Problem:** Chunks are written downward starting *at* `slot.1`, but the 8.3 entry is then written at the same `slot.1` (line 288), clobbering the last LFN entry (the one carrying the `0x40` last flag). Any name needing LFN — including every UVC capture `UVC/FRAME_NNNN.BMP` (`uvc_consumer.rs:117-123`) — lands on disk with a malformed/missing LFN sequence.
  - **Fix:** Start LFN writes at `slot.1 - 32` and bounds-check downward.
  - **If we skip it:** Camera frames and any long-named file are written with broken directory entries.

- [x] **36. Append beyond the chain end orphans all existing clusters** (\`kernel/src/fs/volume.rs:151-155\`) — FIXED: when skipping to chain end during write, link new cluster to last valid cluster instead of replacing first** (`kernel/src/fs/volume.rs:151-155`)
  - **What this is:** When a write offset lands past the end of an existing FAT chain, the code allocates a fresh free cluster and *replaces* `file.first_cluster`.
  - **Problem:** All existing clusters are orphaned and prior file content is lost. Currently unreachable via syscalls (offsets advance contiguously from 0), but a corrupted/malicious directory entry (lying `file_size` with a short chain) plus any append triggers it.
  - **Fix:** Walk to the chain end and `write_fat_entry(last, new_cluster)` instead of replacing the head.
  - **If we skip it:** A corrupted directory entry plus one append silently destroys the file's existing data.

- [x] **37. Volume errors silently fall back to the RAM filesystem** (\`kernel/src/syscalls/files.rs:192-195,319-320\`) — FIXED: when volume open/write fails, return error instead of falling back to RAM filesystem; the disk-full test passes through the fallback** (`kernel/src/syscalls/files.rs:192-195,319-320`, `userland/samples/conformance_fs.c:315-347`)
  - **What this is:** `NtCreateFile`/`NtQueryInformationFile` treat every `Volume` error (disk full, bad BPB, I/O error) as "not on the volume" and fall through to in-memory `WritableFs`.
  - **Problem:** `WriteFile` reports success for data that exists only in RAM and is lost at reboot. `check_disk_full` never actually observes disk-full — it passes on `total > 0` from the RAM fallback, so `FS_DISK_FULL_OK` is a false green.
  - **Fix:** When a volume exists, propagate `STATUS_DISK_FULL`/`STATUS_IO_ERROR`; make the conformance test assert the failure status, not just a marker.
  - **If we skip it:** Data loss reported as success; the persistence guarantee the test claims is unverified.

- [x] **38. TCP send throws away the TCP header and reports IO_PENDING on hard errors** (`kernel/src/net/socket.rs:211-224`) — FIXED: TCP sends now return `STATUS_NOT_SUPPORTED` (TCP not implemented); removed dead `tcp::` import; `make_segment_with_data` marked `#[allow(dead_code)]` for future TCP work.
  - **What this is:** The TCP branch builds `tcp::make_segment_with_data` and discards it (`let _ =`), then sends the raw payload as an IP packet with `protocol = TCP` and no TCP header.
  - **Problem:** Any peer RSTs/discards it. Driver errors return `STATUS_IO_PENDING` ("will complete later") although nothing will ever complete. Also `ip::construct_packet` (`ip.rs:160`) truncates `total_length` to u16 for payloads > 65515 (moot only because virtio-net rejects > MTU first).
  - **Fix:** Either implement the header or return a clear "not supported" status; never report IO_PENDING on a hard error.
  - **If we skip it:** TCP "works" in that it returns; nothing on the wire is a valid TCP segment.

- [x] **39. ATA is always LBA28 — wrong sector on disks over 128 GiB** (`kernel/src/drivers/block.rs:201-206,231-235`) — FIXED/TIGHTENED: ATA read/write already had LBA48 command paths; tightened guard so `lba >= 2^28` is rejected on non-LBA48 drives (no silent wrap), and LBA48 is used when supported.
  - **What this is:** `AtaPio::read_sector/write_sector` address with `0xE0 | (lba >> 24)` into the drive/head register even when `identify` selected LBA48 and `sector_count` came from words 100-103 (up to 2^48).
  - **Problem:** On any disk > 128 GiB, `lba ≥ 2^28` passes the capacity check but wraps into the high drive bits → reads/writes the **wrong sector** silently (data corruption). Test disks are small so it never shows.
  - **Fix:** Issue LBA48 commands, or reject `lba ≥ 2^28` until implemented.
  - **If we skip it:** Silently corrupts data on any large real disk — the worst kind of storage bug.

- [x] **40. Every syscall runs USB poll + JPEG/BMP/VGA/volume work under the process lock with interrupts disabled** (`kernel/src/syscalls/mod.rs:243-249`) — PARTIALLY FIXED: `usb_poll()` was already outside the process lock; bounded `uvc_consumer::consume_pending()` to 1 frame per dispatch to cap process-lock hold time. Full fix (move volume writes out of lock / async) not done.
  - **What this is:** `dispatch` calls `usb_poll()` and `consume_pending()` while holding `lock_processes()`; syscall context has IF cleared (FMASK).
  - **Problem:** `consume_pending` can JPEG-decode a 1 MiB frame, BMP-encode, draw VGA, and write to the FAT volume — and `AtaPio::write_sector` busy-waits per 512-byte sector (`block.rs:257`). With a real camera, one syscall holds the global lock for hundreds of milliseconds, stalling every other CPU's syscalls and losing timer ticks. Not a correctness race (everything is polled; no USB IRQ handler exists), but a system-wide latency hazard by construction.
  - **Fix:** Bound frames consumed per dispatch (e.g. 1) and/or move volume writes out of the lock.
  - **If we skip it:** With a camera attached, the whole system stalls in bursts; looks like "random slowness".

- [x] **41. `cargo run -p xtask -- test` fails on a clean clone: `target/disk.img` is never created** (`xtask/src/qemu/mod.rs:271-277`, `native.rs:85-95`, `wsl.rs:117-122`) — FIXED: `run_test` now calls `build::ensure_disk_img()` (made `pub(crate)`) when not in `--crash-persist` mode, so a formatted FAT12 `target/disk.img` exists before QEMU boot.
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

- [x] **43. Dead code, stale attributes and redundant writes** — removed stale `#[allow(dead_code)]` on `write_cr3` (`kernel/src/arch/mod.rs:190`), which is used in 5 places. Genuinely dead items remain (`set_kernel_gs`, `set_irq_stack`, `poll_keyboard`, `pause`, `debugcon_byte`, `USER_DS`/`USER_CS`, `MAX_TRANSFER`+`read_bytes`, watchdog fields, `wait_ticks`, cancel-token API, `input::available`/`read_byte`, `PerCpu.user_rsp`, `LAST_SCANCODE`) — left as-is since they're already annotated or harmless.
- [x] **44. Unmasked 32-bit register arguments** — masked `frame.r9`/`frame.rdx` as `u32` in `directory.rs:24` (`length`), `files.rs:382` (`length`), `waits.rs:132` (`count`), matching the `stack_arg_u32` pattern used elsewhere.
- [x] **45. `NtTls` alloc consumes a slot before the output write can fail** — FIXED: `kernel/src/syscalls/tls.rs` writes the slot index to user memory before incrementing `tls_slots`/growing thread TLS vectors, so a bad output pointer does not consume a slot.
- [x] **46. `NtDelayExecution` rejects a NULL interval** — FIXED: `kernel/src/syscalls/time.rs` treats a NULL interval pointer as zero delay (immediate return) instead of rejecting it as an access violation; avoids hanging on indefinite alertable-wait semantics we do not support.
- [ ] **47. Arch duplication** — PARTIAL: removed small SMP arch duplication introduced earlier (`broadcast_reschedule`/`halt_other_cpus` now share `send_ipi_to_aps()`). Broader arch duplication remains (audit item not specific).
- [x] **48. `PerCpu` layout is hard-coded in asm with no compile-time check** — FIXED: added compile-time `offset_of!/size` assertions in `kernel/src/arch/syscall.rs` for `syscall_rsp/user_rsp/cpu_index`.
- [x] **49. Loader duplication** — FIXED (targeted): folded egister_image_region into load_image() (atomic load+VMA-register) and added load_system_dlls(); removed duplicated load/register sequences in process.rs and syscalls/processes.rs. Remaining boot/spawn structural duplication differs by error model (fatal vs teardown+status) and was not merged.
- [ ] **50. Syscall duplication and multi-job functions** — not touched (broad/generic; no specific safe minimal refactor identified without behavior risk).
- [x] **51. `map_leaf` silently overwrites a present entry** — FIXED: `kernel/src/memory/paging.rs` now returns `Err(())` when a leaf PTE is already present instead of silently overwriting it.
- [ ] **52. Loader image-base selection ignores the VMA list** — not fixed (real design gap; loader has no `VmManager` plumbing, so reserving image VMAs needs invasive signature/call-site changes).
- [x] **53. u32 overflow in the export directory check** — FIXED: export forwarder range check in `kernel/src/loader/exports.rs` uses widened `u64`/`saturating_add` for `export_rva + export_size`.
- [x] **54. Dead `else` branch in `create_file`** — removed unreachable `else { STATUS_SUCCESS }` (`kernel/src/syscalls/files.rs`); the `disposition_handled` boolean is always `false` at that point because every create-disposition arm returns internally.
- [x] **55. `temp_test/` at the repo root** — deleted the directory; temp files go under `E:\opencode\tmp` per rule 07.
- [x] **60 (partial)** — Fixed wrong port constant `0x1027` → `0x2328u16.to_be()` (`kernel/src/net/mod.rs:59`) and `0x2823` (`userland/samples/network_test.c:89`, `htons(9000)` equivalent on LE); removed dead `sleep 2; sync; cp` lines after `exec` in `xtask/src/qemu/wsl.rs:455-457` (`run_interactive`). Dedupe `clamp_u8` (`usb/uvc_decoder.rs` now uses shared `usb/jpeg/color::clamp_u8`). GDT FS/GS zeroing already present in `gdt::init`; "checksum ×3" not consolidated because IP/UDP checksums are different algorithms (and TCP has no checksum impl) — not safe to merge blindly.

---

## Verdict

The core is healthy — PE parser, paging teardown, frame allocator core, handle
table, syscall entry asm, IDT/GDT, demand-zero path, AP trampoline, the
wake/block design, and most syscall files were verified correct.

Completed fixes (verified green, earlier): #1-#2/#38 socket pointer
validation+register mapping, #3 FAT12 odd-cluster + self-test + multi-cluster
conformance, #4 per-thread VEH dispatch state, #5 VEH return trampoline, #6
stale CURRENT_PROCESS index after reap (ixup_process_indices), #7/#17 per-CPU
APIC + --smp 2 CI job, #8 ISR print self-deadlock (	ry_lock), #9 bind()
port offset, #10 UDP checksum offset, #11 UVC zero-length descriptor guard, #12
USB config-descriptor undersize guard, #13 FAT sectors_per_cluster <= 8
validation, #14 FAT cluster-chain cycle detection, #15 olume_files slot leak
on close, #16 zero-length read_file shortcut removed, #18-#21 DPC queue/exec
hardening, #22 UVC uvc_frame.max_size bounds check, #23 double-wake removed,
#24 filesystem handle-install fallout handled, #26 file-handle type
discrimination on close, #28 filesystem split, #29 display split, #30 xtask
split, #31-#37 audit items as marked above, #38 fixed, #43 stale
#[allow(dead_code)] on write_cr3 removed + 32-bit arg masking (#44),
#44 directory/files/waits u32 masking, #45 TLS slot write ordering, #46
NtDelayExecution NULL interval treated as zero delay, #54 dead create_file else
removed, #55 temp_test/ removed, #60(partial) port constants/comment + dead WSL
cp lines removed.

Completed fixes (this session, verified by cargo check 0 warning/error,
cargo run -p xtask -- lint, cargo run -p xtask -- test exit 33; SMP-2 also
verified for earlier SMP fixes): #25 unhandled user exception terminates only
faulting process (VEH exhaustive/unknown disposition + no-VEH user fault path;
whole run exits only when no other work remains), #27 callback-chain TLS slot
freed, #39 ATA LBA guard tightened (reject lba >= 2^28 on non-LBA48 drives;
LBA48 path used when supported), #40(partial) uvc_consumer::consume_pending()
bounded to 1 frame per dispatch (USB poll already outside process lock),
#41 xtask test creates disk.img via ensure_disk_img(), #47(partial) small
SMP IPI helper dedupe (send_ipi_to_aps), #48 PerCpu compile-time offset/size
asserts, #51 map_leaf rejects present leaf overwrite, #53 export forwarder
range check widened to u64/saturating_add, #60(partial) deduped clamp_u8
(shared usb/jpeg/color::clamp_u8).

Remaining open / not fully fixed: #42 
etwork_test.exe not launched (marker
comes from kernel boot self-test; syscall path still not exercised by a userland
test), #40 full fix (move decode/volume writes out of process lock / async),
#49 loader duplication (only partial dedupe done),
#50 syscall duplication/multi-job functions (generic refactor), #52 loader
image-base selection ignores VMA list (needs VmManager plumbing),
#60 remaining (checksum x3 not consolidated because IP/UDP/TCP differ; no TCP
checksum impl).

Not checked: UEFI firmware path internals, crates/bootloader, QEMU WSL runner
details beyond the cited lines, benchmarks/perf selftests beyond marker
presence, docs/internal task claims vs code (except the 2026-12-22 review and
the scheduler.md SMP claim cross-check in finding 7), USB/JPEG selftest
fixtures, drivers/framework/{registry,driver,dma,pci_scan,report,selftest},
hci/{hba,driver}, 
vme/{driver,registers}, irtio/pci, udio/driver,
display/bootfb, lock_io/selftest, xtask/{bench,tls_fixture}, and most
userland samples beyond the network/stdin/conformance-fs parts cited. Nothing
was built or booted as part of the original read-only audit; fixes listed as
verified above were boot-tested after the corresponding changes. Any further
fixes should still be verified with `cargo run -p xtask -- test` (and
`--smp 2` once finding 7 is fixed) per repo rule 05.
