# Windows Compatibility Matrix

This matrix is the Shakilla Windows-compatibility contract. It is deliberately
conservative: Shakilla is an operating system with a Windows-compatible
user-mode personality, not a general Windows application compatibility layer.
No text in this document may be read as a claim that arbitrary Windows
applications run on Shakilla.

Every row states the exact implemented behavior, its constraints, its
documented deviations from real Windows, and the automated test that proves
it. Anything not covered here is **Unsupported** or **Planned** (see the
[roadmap](../internal/roadmap.md)).

## Status vocabulary and evidence requirements

| Status | Meaning | Evidence requirement |
| --- | --- | --- |
| **Tested** | The documented Shakilla scope of the API is exercised by the automated QEMU test suite on success **and** failure/restriction paths, on both firmwares. Unexercised corners, if any, are listed in the row notes. | Row cites the serial marker and/or conformance check name(s); `cargo run -p xtask -- test` (BIOS) and `--firmware uefi` enforce them via `REQUIRED_MARKERS` / `FAILURE_MARKERS` in `xtask/src/qemu/mod.rs`. |
| **Partial** | The API works, but a material part of its documented scope is unexercised, or its behavior deviates from the Win32 contract in ways the suite documents instead of asserting as correct. | Same as Tested for the exercised part; the row names the unexercised or deviating part and its owning task. |
| **Implemented** | Kernel handler and/or DLL export exist but the automated suite does not exercise them. | None possible yet; the row states what coverage would require. |
| **Stub** | The export exists for shape but performs no real work. | None currently; no Shakilla export is a stub. |
| **Unsupported** | Not implemented. Importing it fails PE loading (unresolved import) or the loader rejects the feature. | Listed in "Not implemented" below. |
| **Planned** | Documented roadmap item, not implemented. | Roadmap entry. |

Evidence rules:

- A **Tested** row must point at an executable test: a serial marker or a
  named conformance check in `userland/samples/` (`hello.c`,
  `conformance.c`, `conformance_fs.c`). The checks live in one image
  (`Apps/hello.exe`) so a single boot verifies the whole documented scope.
- Compatibility claims for third-party applications are governed by the
  [Application Compatibility Workload Register](../internal/application-compatibility-workloads.md),
  not by this matrix. Mapping a PE image is not execution; execution is not
  conformance.
- The previous vocabulary (`Working` / `Implemented (untested)`) maps to
  `Tested` / `Implemented` here. `Working` was retired because it did not
  distinguish "code exists" from "test proves it".

## Syscall numbering: Shakilla SSNs vs Windows NT syscalls

Shakilla uses its **own** syscall numbers `0x00..0x1C` (29 SSNs, defined in
`crates/abi/src/lib.rs`). They follow the Windows x64 syscall *calling
convention* (`R10`/`RDX`/`R8`/`R9` + stack arguments, `RAX` = SSN on entry and
NTSTATUS on return), but the numbering, the handler set and the semantics are
Shakilla-specific:

- `ntdll.dll` exports a naked `syscall` stub for all 29 SSNs, including
  `NtTerminateProcessEx` (SSN `0x18`), which was unreachable from user mode
  before the K-fix batch.
- Unmodified Windows `ntdll.dll` binaries are **not** a target: Windows SSNs,
  syscall semantics and the NT kernel interface differ. The `ntdll.dll` and
  `kernel32.dll` in the initramfs are Shakilla's own builds
  (`crates/wincompat/`).
- `NtTls` (SSN `0x0E`) is a custom Shakilla syscall, not a Windows NT API
  number; `kernel32.dll` exposes the real Win32 `Tls*` signatures on top.

## User-mode DLLs

| Module | Preferred base | Purpose |
| --- | --- | --- |
| `ntdll.dll` | `0x180000000` | Native API syscall stubs + `Rtl*` helpers |
| `kernel32.dll` | `0x180200000` | Win32 wrappers over `ntdll.dll` (imports via raw-dylib) |

Both are `no_std` Rust `cdylib` PE32+ images linked with `/NOENTRY`,
`/NODEFAULTLIB` and an explicit `/BASE`. Exports come from
`#[unsafe(no_mangle)] pub extern "system"` functions. Higher-level DLLs must
call `ntdll.dll`; only `ntdll.dll` executes `syscall`.

## `ntdll.dll` exports

Evidence column: `hello` = marker printed by `userland/samples/hello.c`;
`conform:<name>` = named check in `userland/samples/conformance*.c`;
`run` = every passing test run. Status vocabulary above applies.

| Export (SSN) | Status | Behavior, flags and constraints | Evidence |
| --- | --- | --- | --- |
| `NtTerminateProcess` (`0x00`) | Tested | `CURRENT_PROCESS` pseudo handle only; any other handle returns `STATUS_INVALID_HANDLE`. Terminates **only the calling process** (K3): its threads become Exited, threads waiting on the process are woken, and execution continues in another process when one has a runnable thread — the parent run continues after the child's `ExitProcess`. With no other process to run, the whole run ends: status 0 prints `USER_EXIT_OK` and exits QEMU with host code 33; nonzero prints `USER_EXIT_FAILURE` and exits with 35. The nonzero path is the failure channel guarded by `FAILURE_MARKERS`; passing runs never exercise it. | `run` (`USER_EXIT_OK`, exit 33), `conform:spawn_wait_process` |
| `NtWriteFile` (`0x01`) | Tested | Console handles `0x100`–`0x102` write bytes to COM1 (max 16 MiB per call, 4 KiB chunks). Writable in-memory file handles append at the handle offset. Read-only initramfs handles return `STATUS_ACCESS_DENIED`; unknown handles return `STATUS_INVALID_HANDLE`. `Event`/`ApcRoutine`/`ApcContext`/`ByteOffset`/`Key` are accepted and ignored; no overlapped, pipe or device support. The 16 MiB cap is not exercised by the suite. | `conform:writefile_*`, `conform:writefile_invalid_handle`, all marker output |
| `NtReadFile` (`0x02`) | Tested | Reads opened initramfs and writable-file handles into the user buffer and fills the `IO_STATUS_BLOCK`; a read at EOF succeeds with 0 bytes (deviation D4). `HANDLE_STDIN` (`0x100`) blocks on COM2 until the requested bytes arrive. Unknown/non-`File` handles return `STATUS_INVALID_HANDLE`. Max 16 MiB (cap not exercised). No seek API; reads advance the handle offset. | `hello:FS_READ_OK`, `hello:STDIN_OK`, `conform:readfile_*` |
| `NtClose` (`0x03`) | Tested | Closes kernel-table handles (`0x200`+); the handle value stays invalid afterwards. The three standard handles (`0x100`–`0x102`) are accepted and remain valid. Unknown handles return `STATUS_INVALID_HANDLE`. | `conform:closehandle_*`, `conform:writefile_after_closehandle_std`, `conform:readfile_closed_handle` |
| `NtAllocateVirtualMemory` (`0x04`) | Tested | `CURRENT_PROCESS` only. Requires exactly `MEM_RESERVE \| MEM_COMMIT` (`0x3000`); anything else returns `STATUS_NOT_SUPPORTED`. `Protect` must be one of the six basic page protections (unknown → `STATUS_INVALID_PARAMETER`); `PAGE_NOACCESS` maps without the user bit. `ZeroBits <= 16` (larger values rejected; not exercised). Size 1..=256 MiB rounded up to pages. Base 0 searches `0x7000_0000..0x7F00_0000` at 64 KiB granularity; an explicit base must be page-aligned, free and below the user limit. Maps zeroed pages, writes back base and size. | `hello:VALLOC_OK`, `conform:valloc_*` (4 rejection paths), `conform:valloc_roundtrip` |
| `NtFreeVirtualMemory` (`0x05`) | Tested | `CURRENT_PROCESS` only. `MEM_RELEASE` with `RegionSize == 0` for a previously recorded allocation; `MEM_DECOMMIT` returns `STATUS_NOT_SUPPORTED`; non-zero size, other free types and unrecorded bases return `STATUS_INVALID_PARAMETER`. | `hello:VFREE_OK`, `conform:vfree_*` (3 rejection paths) |
| `NtDelayExecution` (`0x06`) | Partial | Negative interval = relative to now (rounded up to ≥1 PIT tick of 10 ms); positive = absolute tick count since boot; zero = immediate. Waits with interrupts enabled around `HLT`. `Alertable` ignored (no APC delivery exists). The suite exercises the relative path via `Sleep(0)`/`Sleep(10)`; absolute/zero intervals are not exercised through Win32. Owning follow-up: wait-lifecycle semantics (TASK-06). | `conform` (Sleep survival in `check_threads`) |
| `NtQueryPerformanceCounter` (`0x07`) | Tested | Writes `TICKS * 100_000` (10 MHz virtual frequency derived from the 100 Hz PIT; 10 ms resolution) and frequency `10_000_000`. Either pointer may be null at the Nt level; the null-pointer corner is not exercised through `kernel32` (the wrapper always passes a local frequency). | `hello:QPC_OK`, `conform:qpc_first/second/monotonic` |
| `NtCreateThread` (`0x08`) | Tested | Shakilla-specific simplified thread creation. Maps a 1 MiB user stack (or requested page-aligned size, max 16 MiB — cap not exercised) growing down from `0x4000_0000`, plus a TEB from the `0x6100_0000` pool (pool exhaustion not exercised). A stack size near `u64::MAX` is rejected with `STATUS_INVALID_PARAMETER` (checked round-up, TASK-05); a stack/TEB range that overlaps an existing mapping is rejected with `STATUS_CONFLICTING_ADDRESSES` instead of silently overwriting it. On any failure the mappings and handle are rolled back — no thread becomes schedulable without a delivered handle. Writes `ntdll!RtlUserThreadStart` as the thread return address; queues Ready or Suspended (`CREATE_SUSPENDED`); other flags return `STATUS_NOT_SUPPORTED`. `ThreadId` output pointer may be NULL (Win32 semantics). Start address must be a non-null user address. | `hello:THREAD_OK`, `conform:createthread_*`, `conform:createthread_null_tid` |
| `NtExitThread` (`0x09`) | Tested | Marks the calling thread Exited, wakes threads waiting on its handle, schedules another thread of the same process. When the calling thread was the process's last live thread, the process itself terminates with the thread's exit code (K3): same-process waiters on the process handle wake, and if no other process has a runnable thread the run ends. | `hello:THREAD_WAIT_OK`, every created thread in the suite |
| `NtWaitForSingleObject` (`0x0A`) | Tested | Waits on thread handles (satisfied when Exited), event handles (satisfied when signaled) and **process handles** (satisfied when all the target's threads exited; K3 — a cross-process wait is released system-wide by `sched::wake_process`); all other handle types return `STATUS_INVALID_HANDLE`. Timeout (NT convention, K2): null = infinite; negative = relative 100ns interval converted to ticks; zero = poll (return now); positive = absolute PIT ticks. `Alertable` ignored. Result-level `WAIT_OBJECT_0`/`WAIT_TIMEOUT`/`WAIT_FAILED` behavior is tested. | `hello:THREAD_WAIT_OK`, `hello:EVENT_OK`, `conform:wait_single_*` (incl. `wait_single_poll_*`), `conform:spawn_wait_process` |
| `NtCreateFile` (`0x0B`) | Tested | Paths must resolve under `C:\Shakilla\` (case-insensitive; anything else → `STATUS_OBJECT_NAME_NOT_FOUND`). `OPEN_EXISTING` + `GENERIC_READ` opens read-only initramfs files. `CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/`TRUNCATE_EXISTING` + `GENERIC_WRITE` create/open files in the per-process writable in-memory filesystem (64 MiB per file, 4096 files). Create dispositions consult the read-only initramfs namespace first and never shadow it: `CREATE_NEW` on an existing name (writable or initramfs) → `STATUS_OBJECT_NAME_COLLISION`; other create dispositions on an initramfs name → `STATUS_ACCESS_DENIED`. Writable handles honor exactly the requested access: `readable`/`writable` reflect `GENERIC_READ`/`GENERIC_WRITE`, and reading a write-only handle returns `STATUS_ACCESS_DENIED`. `OPEN_EXISTING` never resolves writable files (deviation D6 note); reopen them with `OPEN_ALWAYS`. Write access without `FILE_SHARE_READ` → `STATUS_ACCESS_DENIED`. Desired access without read or write → `STATUS_ACCESS_DENIED`. UTF-16 name ≤ 512 units. No directories, security descriptors, EA or create options. | `hello:FS_OPEN_OK`, `conform:createfile_*` (4 rejection paths), `conform:writable_*` (create/write/read/reopen/collision/write-only denial), `conform:create_new_initramfs_shadow*`, `conform:create_always_initramfs_denied` |
| `NtQueryInformationFile` (`0x0C`) | Partial | `FileStandardInformation` (class 5, 24 bytes) and `FilePositionInformation` (class 4, 8 bytes) for initramfs and writable files; other classes return `STATUS_INVALID_INFO_CLASS`; short buffers return `STATUS_BUFFER_TOO_SMALL`. Class 5 is exercised through `GetFileSizeEx`; class 4 has no Win32 wrapper and is not exercised. | `conform:getfilesizeex_*` |
| `NtYieldExecution` (`0x0D`) | Tested | Schedules another Ready thread; returns immediately (success) when the current thread is the only runnable one. | `conform:switchtothread` |
| `NtTls` (`0x0E`) | Tested | Custom per-thread TLS slot operations (`TLS_ALLOC`/`TLS_FREE`/`TLS_SET_VALUE`/`TLS_GET_VALUE`). Alloc grows the slot table for every existing thread; threads created later are sized to the current slot count. At most 256 slots per process (TASK-05 cap; exhaustion returns `STATUS_NO_MEMORY`). Invalid slots return `STATUS_INVALID_PARAMETER` for set/free; get on an unset or invalid slot returns NULL with success (deviation D5). | `hello:TLS_OK`, `conform:tls_*` |
| `NtCreateEvent` (`0x0F`) | Tested | Process-local event object; `ManualReset` and `InitialState` must be 0 or 1 (otherwise `STATUS_INVALID_PARAMETER`); `kernel32` normalizes Win32 `BOOL` arguments (nonzero = TRUE) before the call. No named events; the handle is process-local. | `conform:createevent*` |
| `NtSetEvent` (`0x10`) | Tested | Signals the event and wakes every thread blocked on the handle. Auto-reset events are consumed on signal even when no thread is waiting (deviation D4a). Signaling an invalid handle returns `STATUS_INVALID_HANDLE`. | `conform:setevent_*`, `conform:setevent_observable`, `conform:autoreset_consumed_without_waiter`, `hello:EVENT_OK` |
| `NtResetEvent` (`0x11`) | Tested | Clears the event state; observable through a subsequent wait that times out. Invalid handle → `STATUS_INVALID_HANDLE`. | `conform:resetevent_*`, `conform:resetevent_observable` |
| `NtResumeThread` (`0x12`) | Tested | Moves a `Suspended` thread to `Ready`. Returns the **previous suspend count (0 or 1) as the NTSTATUS value** — Shakilla-specific, not a status code (deviation D7). Non-thread handles return `STATUS_INVALID_HANDLE`. | `hello:RESUME_THREAD_OK`, `conform:resumethread_first_count/second_count/invalid` |
| `NtWaitForMultipleObjects` (`0x13`) | Tested | Waits on 1..=64 thread/event handles (count 0 or >64 → `STATUS_INVALID_PARAMETER`). `WaitAll` waits for all; otherwise any one. Immediate satisfaction returns `WAIT_OBJECT_0` (WaitAll) or `WAIT_OBJECT_0 + index`. Timeout semantics follow K2 (negative = relative, zero = poll). **K1 fixed:** `wake_handle` evaluates multi-object waiters in two passes (immutable evaluation, then mutation), so a blocked waiter is woken by `SetEvent`/thread exit; `WaitAll` resumes with `WAIT_OBJECT_0`, `WaitAny` with `WAIT_OBJECT_0 + first index`. **Process handles are rejected** with `STATUS_NOT_SUPPORTED` (a blocked multi-object waiter can only be woken through its own process's handle table; cross-process wakes in multi-object sets remain TASK-06 scope). | `hello:WAIT_MULTI_OK`, `conform:wait_multiple_zero_count`, `conform:wmo_waitall_blocking`, `conform:wmo_waitany_blocking`, `conform:wmo_process_handle_rejected` |
| `NtAddVectoredExceptionHandler` (`0x14`) | Implemented | Registers a user-mode VEH handler; returns `STATUS_SUCCESS` (the address is not returned in the status slot — the truncation deviation D8 is resolved by TASK-05). The handler address must lie inside a loaded module image; anything else is `STATUS_INVALID_PARAMETER`. A fault raised while an exception is already being dispatched is fatal instead of recursive. Not exercised by the suite. Coverage requires a sample that registers a handler and triggers a user-mode fault. | — |
| `NtRemoveVectoredExceptionHandler` (`0x15`) | Implemented | Removes a registered handler. Not exercised. | — |
| `NtExceptionComplete` (`0x16`) | Implemented | Called by the VEH trampoline: `EXCEPTION_CONTINUE_EXECUTION` resumes, `EXCEPTION_CONTINUE_SEARCH` tries the next handler, anything else terminates the process. Not exercised. | — |
| `NtCreateProcess` (`0x17`) | Tested | MVP: ignores the image path and always loads `Apps/child.exe` from the initramfs into a new address space; only `CREATE_PROCESS_SUSPENDED` accepted. Output pointers are validated before any kernel state changes; at most 64 processes exist (TASK-05 cap). If an output write still fails, the new process is made inert (its threads never run) instead of running orphaned. K3: the child's main thread starts **runnable** (a suspended child would deadlock the cooperative scheduler until TASK-06 adds resume), the process handle goes to the caller's table and is waitable (`NtWaitForSingleObject`), and the child's `ExitProcess` terminates only the child — the parent run continues and the serial shows `CHILD_OK`. The thread handle value belongs to the child's table and is not usable from the caller (deviation D1). | `conform:spawn_*`, `run` (`CHILD_OK`) |
| `NtTerminateProcessEx` (`0x18`) | Implemented | Per-process termination by handle, reached through the `ntdll` stub added in the K-fix batch. The handle must be a process handle in the caller's own handle table (TASK-05); thread/event handles and unknown values return `STATUS_INVALID_HANDLE`. The target's threads become Exited and its waiters wake through the same release path as `NtTerminateProcess(CURRENT_PROCESS)` (K3). Not directly exercised by the samples. | — |
| `NtQueryDirectoryFile` (`0x19`) | Implemented | Enumerates the writable in-memory filesystem as `FILE_NAMES_INFORMATION` (class 9) through writable file handles; other classes → `STATUS_INVALID_INFO_CLASS`. Names are the stored keys (relative to `C:\Shakilla\`, uppercase). No Win32 wrapper; not exercised. | — |
| `NtCreateKey` (`0x1A`) | Implemented | Creates or opens a key in the per-process in-memory registry (flat store, ≤1024 keys, ≤256 UTF-16 units per path/value, case-insensitive normalized). The only output is the handle written through `PHANDLE` (the contract has no IOSB). The `UNICODE_STRING` buffer is range-validated before reading (TASK-05). No Win32 wrapper; not exercised. | — |
| `NtSetValueKey` (`0x1B`) | Implemented | Writes a UTF-16 value; name and data buffers are range-validated (TASK-05). No IOSB in the contract. MVP quirk: the value is stored under the **value name** in the same flat store, not under `key\value_name`. Not exercised. | — |
| `NtQueryValueKey` (`0x1C`) | Implemented | Reads a value back by name; missing name → `STATUS_OBJECT_NAME_NOT_FOUND`; short buffer → `STATUS_BUFFER_TOO_SMALL`; the byte count is written to the `PULONG ResultLength` argument (TASK-05). Not exercised. | — |
| `RtlExitUserProcess` | Implemented | Forwarder to `NtTerminateProcess(CURRENT_PROCESS, status)`. The samples use `kernel32!ExitProcess` instead, so this export is not exercised. | — |
| `RtlUserThreadStart` | Tested | Thread exit trampoline: forwards the thread function's `EAX` result to `NtExitThread`. Every created thread exits through it. | every `conform` thread check |
| `RtlUserThreadStartThunk` | Tested | Thread entry trampoline: moves the parameter from `R10` into `RCX` and jumps to the start address in `R8`. Every created thread enters through it. | every `conform` thread check |

## `kernel32.dll` exports

All 35 exports listed in `crates/wincompat/kernel32/kernel32.def`. Unresolved
NTSTATUS values are translated by `ntstatus_to_win32` in
`crates/wincompat/kernel32/src/lib.rs`; the full mapping:

| NTSTATUS | Win32 error |
| --- | --- |
| `STATUS_SUCCESS` | 0 (`ERROR_SUCCESS`) |
| `STATUS_INVALID_HANDLE` | 6 (`ERROR_INVALID_HANDLE`) |
| `STATUS_INVALID_PARAMETER` | 87 (`ERROR_INVALID_PARAMETER`) |
| `STATUS_ACCESS_DENIED` | 5 (`ERROR_ACCESS_DENIED`) |
| `STATUS_NOT_IMPLEMENTED` / `STATUS_NOT_SUPPORTED` | 50 (`ERROR_NOT_SUPPORTED`) |
| `STATUS_NO_MEMORY` | 8 (`ERROR_NOT_ENOUGH_MEMORY`) |
| `STATUS_BUFFER_TOO_SMALL` | 122 (`ERROR_INSUFFICIENT_BUFFER`) |
| `STATUS_ACCESS_VIOLATION` | 998 (`ERROR_NOACCESS`) |
| `STATUS_CONFLICTING_ADDRESSES` | 487 (`ERROR_INVALID_ADDRESS`) |
| anything else (e.g. `STATUS_OBJECT_NAME_NOT_FOUND`, `STATUS_OBJECT_NAME_COLLISION`, `STATUS_TIMEOUT` as an error) | 317 (`ERROR_MR_MID_NOT_FOUND`) |

| API | Status | Behavior, flags and constraints | Evidence |
| --- | --- | --- | --- |
| `ExitProcess` | Tested | `NtTerminateProcess(CURRENT_PROCESS, code)`; code 0 prints `USER_EXIT_OK`, exits QEMU with 33. Never returns. | `run` |
| `TerminateProcess` | Partial | Only `CURRENT_PROCESS` (`-1`) is accepted; the success path ends the whole run (guarded, unexercised in passing runs). Other handles set error 5 and return `FALSE` — tested. | `conform:terminateprocess_invalid` |
| `GetCommandLineW` | Tested | Reads TEB `+0x60` → PEB `+0x20` → `ProcessParameters.CommandLine` (`+0x70`, header) → `.Buffer` (`+0x78`); returns UTF-16 `"hello.exe"`. | `hello:CMDLINE_OK` |
| `GetCurrentProcess` | Tested | Pseudo handle `-1`. | `conform:getcurrentprocess_pseudo` |
| `GetCurrentThread` | Tested | Pseudo handle `-2`. | `conform:getcurrentthread_pseudo` |
| `GetCurrentProcessId` | Tested | Low 32 bits of TEB `ClientId.UniqueProcess` (`1`). | `hello:IDS_OK` |
| `GetCurrentThreadId` | Tested | Low 32 bits of TEB `ClientId.UniqueThread` (`1`). | `hello:IDS_OK` |
| `GetLastError` / `SetLastError` | Tested | TEB `LastErrorValue` at `gs:[0x68]`; round-trip tested. Successful wrapper calls clear it to 0. | `conform:setlasterror_roundtrip`, `conform:*_clears_error` |
| `GetStdHandle` | Tested | Maps `-10`/`-11`/`-12` to `0x100`/`0x101`/`0x102`; other values return `INVALID_HANDLE_VALUE` with error 6. | `conform:getstdhandle_*` |
| `QueryPerformanceCounter` | Tested | Wraps `NtQueryPerformanceCounter`; `TRUE`/`FALSE` + last error; monotonic within a run. | `hello:QPC_OK`, `conform:qpc_*` |
| `Sleep` | Partial | `0` returns immediately; otherwise blocks ≥1 PIT tick (10 ms granularity, deviation D9). Another Ready thread runs while sleeping. | `conform` (Sleep survival) |
| `VirtualAlloc` | Tested | Wraps `NtAllocateVirtualMemory` with `ZeroBits = 0`; returns the base or `0` + last error (50/87 paths tested). | `hello:VALLOC_OK`, `conform:valloc_*` |
| `VirtualFree` | Tested | Wraps `NtFreeVirtualMemory`; only `MEM_RELEASE` with size 0 succeeds. | `hello:VFREE_OK`, `conform:vfree_*` |
| `WriteFile` | Tested | Console handles → COM1; writable-file handles → writable FS; everything else fails with error 6. Stores bytes written; zero-length writes succeed. | `conform:writefile_*`, all marker output |
| `WriteConsoleA` | Tested | Forwards to `WriteFile` for console handles; ANSI only, console modes ignored. | `conform:writeconsolea_*` |
| `CreateThread` | Tested | Wraps `NtCreateThread`; flags `0` or `CREATE_SUSPENDED` only; NULL start → error 87; other flags → error 50; `lpThreadId` optional. | `hello:THREAD_OK`, `conform:createthread_*` |
| `CreateProcessA` | Implemented | MVP wrapper around `NtCreateProcess`: always loads `Apps/child.exe`; most parameters ignored. K3: fills the 24-byte `PROCESS_INFORMATION` (`hProcess` waitable in the caller's table, `hThread` is the child-table value and not usable from the caller — deviation D1, `dwProcessId`, `dwThreadId`). | `conform:spawn_create`, `spawn_process_handle`, `spawn_process_id`, `spawn_thread_id` |
| `ExitThread` | Tested | Wraps `NtExitThread`; never returns. | every created thread |
| `WaitForSingleObject` | Tested | Thread/event handles; `WAIT_OBJECT_0`, `WAIT_TIMEOUT` or `WAIT_FAILED` + last error (6 for bad handles). K2: the wrapper sends a negative relative timeout (`ms × 10000` negated), so finite timeouts are relative and zero polls. | `hello:THREAD_WAIT_OK`, `hello:EVENT_OK`, `conform:wait_single_*` (incl. poll checks) |
| `SwitchToThread` | Tested | Wraps `NtYieldExecution`; returns `TRUE`. | `conform:switchtothread` |
| `CreateFileA` | Tested | ANSI paths (≤259 chars; longer or NULL → error 123); maps to `NtCreateFile`. No `CreateFileW`, security attributes, templates or write access to initramfs files. | `hello:FS_OPEN_OK`, `conform:createfile_*`, `conform:writable_*` |
| `ReadFile` | Tested | Works for opened initramfs/writable handles and stdin (COM2); EOF returns `TRUE` + 0 bytes (deviation D4). | `hello:FS_READ_OK`, `hello:STDIN_OK`, `conform:readfile_*` |
| `CloseHandle` | Tested | Wraps `NtClose`. | `conform:closehandle_*` |
| `GetFileSizeEx` | Tested | Wraps class 5 and returns `EndOfFile`; NULL pointer → error 87; invalid handle → error 6. | `conform:getfilesizeex_*` |
| `TlsAlloc` / `TlsFree` / `TlsSetValue` / `TlsGetValue` | Tested | Wrap `NtTls`. `TlsFree`/`TlsSetValue` on invalid slots → error 87; `TlsGetValue` on unset/invalid slots → NULL (deviation D5). | `hello:TLS_OK`, `conform:tls_*` |
| `CreateEventA` / `CreateEventW` | Tested | Wrap `NtCreateEvent`; name parameter ignored (no named events). Win32 `BOOL` parameters are normalized by the wrapper (any nonzero value is TRUE); the strict 0/1 validation remains at the Nt level for direct native callers. | `conform:createevent*`, `conform:createevent_nonzero_*` |
| `SetEvent` / `ResetEvent` | Tested | Wrap `NtSetEvent`/`NtResetEvent`; observable through waits; invalid handle → error 6. | `conform:setevent_*`, `conform:resetevent_*` |
| `ResumeThread` | Tested | Wraps `NtResumeThread`; returns the previous suspend count (0 or 1) or `0xFFFFFFFF` + error 6. | `conform:resumethread_*` |
| `WaitForMultipleObjects` | Tested | Wraps `NtWaitForMultipleObjects`; returns `WAIT_OBJECT_0 + index`, `WAIT_TIMEOUT` or `WAIT_FAILED`. Immediate-satisfaction and blocking cases tested (K1); process handles rejected with error 50 (`ERROR_NOT_SUPPORTED`). | `hello:WAIT_MULTI_OK`, `conform:wait_multiple_zero_count`, `conform:wmo_waitall_blocking`, `conform:wmo_waitany_blocking` |

## Documented deviations from Win32 behavior

These are the observed Shakilla behaviors that differ from real Windows. The
suite asserts the Shakilla behavior where noted, so regressions are visible;
the matrix never presents them as Windows-compatible.

| # | Deviation | Where | Asserted by suite |
| --- | --- | --- | --- |
| D1 | `NtWriteFile` accepts the stdin handle `0x100` as a console handle (writes go to COM1). | `kernel/src/syscalls/io.rs` | No (serial noise) |
| D2 | ~~Wait timeouts: `kernel32` passes milliseconds × 10 000 as a **positive** value, which the kernel interprets as an **absolute** PIT tick count~~ **Resolved by the K-fix batch (K2):** `kernel32` sends a negative relative value (ms × 10 000, negated); the kernel converts negative values to ticks-from-now, keeps positive values as absolute PIT ticks (NT convention) and treats zero as a poll. | `kernel32/src/threads.rs`, `kernel/src/syscalls/waits.rs` | Yes (`conform:wait_single_timeout` + poll checks) |
| D3 | ~~`WaitForSingleObject(handle, 0)` waits infinitely~~ **Resolved by the K-fix batch (K2):** zero timeout polls — unsignaled returns `WAIT_TIMEOUT` immediately, signaled returns `WAIT_OBJECT_0`. | same as D2 | Yes (`conform:wait_single_poll_unsignaled`, `conform:wait_single_poll_signaled`) |
| D4 | A read at EOF succeeds with 0 bytes; Windows returns `FALSE` + `ERROR_HANDLE_EOF` (38). | `kernel/src/syscalls/io.rs` | Yes (`conform:readfile_sample_eof`) |
| D4a | Auto-reset events are consumed on signal even with no waiter; Windows keeps them signaled until a waiter consumes it. With multiple waiters, one signal releases all. | `kernel/src/sched/mod.rs` (`wake_handle`) | Yes (`conform:autoreset_consumed_without_waiter`) |
| D5 | `TlsGetValue` on an unset or invalid slot returns NULL with success; Windows sets `ERROR_INVALID_PARAMETER` (87) for invalid slots. | `kernel/src/syscalls/tls.rs` | Result only (`conform:tls_getvalue_invalid_slot`) |
| D6 | `STATUS_OBJECT_NAME_NOT_FOUND` and `STATUS_OBJECT_NAME_COLLISION` map to Win32 317; Windows maps them to 2/3/183 via `FormatMessage`. `OPEN_EXISTING` never resolves writable-FS files (reopen with `OPEN_ALWAYS`). | `kernel32/src/lib.rs`, `kernel/src/syscalls/files.rs` | Yes (`conform:createfile_missing_file_error`, `conform:writable_create_new_collision_error`) |
| D7 | `NtResumeThread` returns the previous suspend count (0/1) as the NTSTATUS value; NTSTATUS values are not used this way on Windows. | `kernel/src/syscalls/threads.rs` | Yes (`conform:resumethread_first_count/second_count`) |
| D8 | ~~`NtAddVectoredExceptionHandler` returns the handler address truncated to the 32-bit status slot.~~ **Resolved by TASK-05**: the syscall now returns `STATUS_SUCCESS`; `NtRemoveVectoredExceptionHandler` identifies the handler by its address argument. | `kernel/src/syscalls/exceptions.rs` | No (VEH unexercised) |
| D9 | `Sleep` granularity is the 10 ms PIT tick, minimum one tick. | `kernel32/src/lib.rs`, `kernel/src/syscalls/time.rs` | No (timing not asserted) |

## Known defects (not fixed by this task)

| # | Defect | Evidence | Owner |
| --- | --- | --- | --- |
| K1 | ~~Threads blocked in `NtWaitForMultipleObjects` are never woken~~ **Fixed (K-fix batch):** `wake_handle` evaluates every waiter — single- and multi-object — in an immutable pass, collects the threads to wake (WaitAll: all satisfied; WaitAny: any satisfied, resume value `WAIT_OBJECT_0 + first index`), then applies the state changes in a second pass. | `kernel/src/sched/mod.rs::wake_handle`; TASK-02 audit V-02 symptom, TASK-03 RAX-convention root cause | done |
| K2 | ~~Wait timeout sign convention (D2/D3)~~ **Fixed (K-fix batch):** negative = relative interval, zero = poll, positive = absolute ticks (NT convention); `kernel32` sends negative relative values. | `kernel32/src/threads.rs`, `kernel/src/syscalls/waits.rs` | done |
| K3 | ~~`CreateProcessA`/`NtCreateProcess` dormant: child process lifecycle undefined~~ **Fixed (K-fix batch):** `NtTerminateProcess(CURRENT_PROCESS)` terminates only the calling process, process handles are waitable via `NtWaitForSingleObject`, `NtTerminateProcessEx` has an `ntdll` stub, `CreateProcessA` fills `PROCESS_INFORMATION`, and the last-thread `NtExitThread` auto-terminates its process. Remaining TASK-06 scope: cross-process thread handles, suspended-child resume, zombie process cleanup, multi-object process waits. | `kernel/src/syscalls/{process,processes,waits}.rs`, `kernel/src/sched/mod.rs`, TASK-02 audit V-03 | done (TASK-06 remainder tracked) |
| K4 | TLS-callback path implemented but unverified: no test image carries a PE TLS directory (MinGW `-nostdlib` emits none; `TLSTableRVA: 0x0` in all four shipped images). | `kernel/src/loader/tls.rs`, TASK-02 audit V-01, relocation evidence | TASK-04 |
| K5 | Registry, directory enumeration and VEH syscalls have no Win32 wrappers and no automated coverage; testing them needs direct `ntdll` imports in samples (no `ntdll` import library is built yet). | `kernel/src/syscalls/{registry,directory,exceptions}.rs` | Follow-up coverage task (see roadmap) |

## Not implemented

### Unsupported DLLs and binary formats

Importing any of these fails PE loading with an unresolved-import error
(`imports: imported DLL is not loaded` / `imports: unresolved symbol`):

- `kernelbase.dll`, `advapi32.dll`, `user32.dll`, `gdi32.dll`, `shell32.dll`,
  `msvcrt.dll`, UCRT, `ws2_32.dll`, `ole32.dll` — and every other Windows DLL.
  Only `ntdll.dll` and `kernel32.dll` exist; imports resolve against already
  loaded modules only (no on-demand DLL loading, no API sets, no KnownDLLs).
- PE32 (32-bit), ARM64 and other machine types: rejected by the loader.
- PE features: forwarded exports (rejected), delay-load imports, bound imports,
  load configuration directory, resources, manifests, COM, .NET metadata, TLS
  directory data (callbacks are chained but no shipped image carries a TLS
  directory — K4), SEH frame-based exception handling and stack unwinding
  (only vectored handlers exist), DLL load notifications.
- Unmodified Windows `ntdll.dll`/`kernel32.dll` binaries (see syscall
  numbering section above).
- GUI, networking, audio, drivers, power management, SMP, fibers, APCs,
  timers, mutexes/semaphores, pipes, mailslots, memory-mapped files,
  persistent (on-disk) files, real directories, persistent registry.
- Unmodified WinRust shell binaries (`topbar`, `reshell`, `rust-explorer`,
  `rust-search`, `rtaskmgr-win32`, ...). WinRust is a set of native Win32
  Windows shell replacements, not an operating system; running those binaries
  would require the GUI, shell, NTFS and process-investigation surfaces that
  Shakilla does not implement. See the
  [workload register](../internal/application-compatibility-workloads.md).

### PE loader support (validated against `kernel/src/loader/`)

| Feature | Status |
| --- | --- |
| PE32+ (`0x20B`) x86_64 (`0x8664`) images | Supported |
| PE32 / ARM64 / other machines | Rejected |
| Section alignment `0x1000`, file alignment 1..`0x10000` | Required |
| ≤96 sections, `SizeOfImage` ≤256 MiB, `SizeOfHeaders` ≤ min(SizeOfImage, file size) | Enforced |
| Section raw ranges and section ends validated against file and `SizeOfImage` | Enforced |
| Headers and section raw data mapping | Supported |
| BSS tails and zero-filled pages | Supported (zeroed frames) |
| Base relocations `ABSOLUTE`, `HIGHLOW`, `DIR64` (≤4096 blocks, targets must lie inside the image) | Supported; other types fail |
| Preferred base honored when page-aligned, in the user range (≥1 GiB) and free | Yes |
| Fallback window when the preferred base is occupied | `0x1_0000_0000..0x3_0000_0000` (1..3 GiB), 64 KiB steps; requires a relocation directory |
| Import resolution by name (hint/name table) and ordinal (thunk bit 63) | Supported against already loaded modules, case-insensitive base name; ≤512 descriptors, ≤65 536 thunks per descriptor, names ≤256 bytes |
| Forwarded exports | Rejected (`exports: forwarded exports are not supported`) |
| Delay-load imports, bound imports, load config | Ignored / unsupported |
| TLS directory / callbacks | Parsed and chained before the entry point; unverified — no shipped image carries a TLS directory (K4) |
| Section protections | Executable from `IMAGE_SCN_MEM_EXECUTE`, writable from `IMAGE_SCN_MEM_WRITE`, otherwise user read-only + NX; RWX sections allowed (no W^X policy) |

Relocation-table facts for the four shipped images (llvm-readobj evidence,
TASK-03 verification):

| Image | ImageBase | Base relocation table | TLS directory |
| --- | --- | --- | --- |
| `ntdll.dll` | `0x180000000` | none — loadable only at its preferred base | none |
| `kernel32.dll` | `0x180200000` | none — loadable only at its preferred base | none |
| `Apps/hello.exe` | `0x140000000` | present (1 block) | none |
| `Apps/child.exe` | `0x150000000` | none — loadable only at its preferred base | none |

All four load at their preferred bases in the fixed boot order
(`ntdll.dll` → `kernel32.dll` → `Apps/hello.exe`).

## Environment and process contract

- One initial process (PID 1) with a main thread (TID 1) and user-created
  threads (TID 2 and above). Threads share the process address space.
- Main user stack: 1 MiB at `0x5000_0000`; entry RSP `STACK_TOP - 8` (16-byte
  aligned top minus 8 to match Windows x64 function entry alignment). Created
  thread stacks are allocated downward from `0x4000_0000` and their TEBs from
  the `0x6100_0000` pool.
- Command line `"hello.exe"`; image path `C:\Shakilla\Apps\hello.exe`.
- Standard handles: stdin `0x100`, stdout `0x101`, stderr `0x102`. Kernel
  objects use handle values `0x200` and above. Pseudo handles: process `-1`,
  thread `-2`.
- Per-process resource caps (TASK-05): 16384 kernel handles, 256 TLS slots,
  64 processes system-wide. Exhaustion returns `STATUS_NO_MEMORY` (mapped to
  Win32 error 8); the caps bound kernel heap growth from one misbehaving
  process.
- `Apps/hello.exe` is built by xtask from `userland/samples/hello.c`,
  `conformance.c`, `conformance_fs.c` and `conformance_proc.c`. It exercises
  the smoke-test markers (`HELLO_PE_OK`, `CMDLINE_OK`, `VALLOC_OK`, `VFREE_OK`,
  `QPC_OK`, `IDS_OK`, `THREAD_OK`, `THREAD_WAIT_OK`, `FS_OPEN_OK`, `FS_READ_OK`,
  `EVENT_OK`, `TLS_OK`, `RESUME_THREAD_OK`, `WAIT_MULTI_OK`, `STDIN_OK`,
  `USER_EXIT_OK`) and the conformance suite
  (`CONFORM_ALL_OK` / `CONFORM_FAIL <name>`). `Apps/child.exe` ships in the
  initramfs and is spawned by the K3 process-lifecycle checks
  (`conformance_proc.c`); the child prints `CHILD_OK` before exiting. The
  sample's dormant TLS callback (`TLS_CALLBACK_OK`) does not run because the
  MinGW build produces no PE TLS directory (K4).

## Verification

`cargo run -p xtask -- test` (and `--firmware uefi`) requires every marker in
`REQUIRED_MARKERS` (`xtask/src/qemu/mod.rs`):

```
KERNEL_OK, HELLO_PE_OK, CMDLINE_OK, VALLOC_OK, VFREE_OK, QPC_OK, IDS_OK,
THREAD_OK, THREAD_WAIT_OK, FS_READ_OK, EVENT_OK, RESUME_THREAD_OK, TLS_OK,
WAIT_MULTI_OK, CONFORM_ALL_OK, CHILD_OK, USER_EXIT_OK,
UVC_SELFTEST_OK, UVC_NEGOTIATE_OK, UVC_CONSUMER_OK, UVC_MJPEG_OK
```

and rejects failure markers (`KERNEL PANIC`, `USER_EXCEPTION`,
`USER_EXIT_FAILURE`, `STDIN_FAIL`, `RESUME_THREAD_FAIL`, `WAIT_MULTI_FAIL`,
`CHILD_SPAWN_FAIL`, `CONFORM_FAIL`, ...), requiring QEMU exit code 33. The
stdin scenario additionally prints `STDIN_READY` before the injected byte and
`STDIN_OK` after it.

The conformance suite prints one `CONFORM_ALL_OK` marker when every named
check passes and one `CONFORM_FAIL <name> [err=<got> want=<want>]` line per
failed check; the check names above are the stable evidence identifiers for
this matrix. Both firmwares must pass for a Tested claim to stand; the
verification runs for the current matrix revision are recorded in the TASK-03
task file and audit record under `docs/internal/`.

This is the only claim of working behavior; anything not covered by the code
paths and tests above is unimplemented or unverified.