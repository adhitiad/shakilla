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
  `conformance.c`, `conformance_fs.c`, `conformance_proc.c`). The checks live in one image
  (`Apps/hello.exe`) so a single boot verifies the whole documented scope.
- Compatibility claims for third-party applications are governed by the
  [Application Compatibility Workload Register](../internal/application-compatibility-workloads.md),
  not by this matrix. Mapping a PE image is not execution; execution is not
  conformance.
- Subsystem-level status (boot, memory, scheduler, syscall, PE, filesystem,
  input, USB, userland, release) with its evidence and review cadence lives in
  [status.md](../internal/status.md); this matrix remains the per-API contract.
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
| `NtTerminateProcess` (`0x00`) | Tested | `CURRENT_PROCESS` pseudo handle only; any other handle returns `STATUS_INVALID_HANDLE`. Terminates **only the calling process** (K3): every thread becomes Exited, waiters on its process/thread handles wake system-wide through `sched::wake::wake_waiters` (single- and multi-object waits), and execution continues in another process when one has a runnable thread — the parent run continues after the child's `ExitProcess`. With no other process to run, the whole run ends: status 0 prints `USER_EXIT_OK` and exits QEMU with host code 33; nonzero prints `USER_EXIT_FAILURE` and exits with 35. The nonzero path is the failure channel guarded by `FAILURE_MARKERS`; passing runs never exercise it. | `run` (`USER_EXIT_OK`, exit 33), `conform:spawn_wait_process` |
| `NtWriteFile` (`0x01`) | Tested | Console handles `0x100`–`0x102` write bytes to COM1 (max 16 MiB per call, 4 KiB chunks). Writable file handles (initramfs write attempts, in-memory `WritableFs`, and block-backed `Volume`) write at the handle offset. Read-only initramfs handles return `STATUS_ACCESS_DENIED`; unknown handles return `STATUS_INVALID_HANDLE`. Volume write errors return `STATUS_DISK_FULL` or `STATUS_IO_ERROR`. `Event`/`ApcRoutine`/`ApcContext`/`ByteOffset`/`Key` are accepted and ignored; no overlapped, pipe or device support. The 16 MiB cap is not exercised by the suite. | `conform:writefile_*`, `conform:writefile_invalid_handle`, all marker output, `conform:diskfull_*` |
| `NtReadFile` (`0x02`) | Tested | Reads opened initramfs, in-memory `WritableFs` and block-backed `Volume` handles into the user buffer and fills the `IO_STATUS_BLOCK`; a read at EOF succeeds with 0 bytes (deviation D4). `HANDLE_STDIN` (`0x100`) reads COM2 (`0x2F8`) and blocks until the requested bytes arrive or a bounded timeout (~10 s on the PIT tick clock) elapses; on timeout it returns `STATUS_IO_ERROR` so the caller observes a failed read instead of hanging. Unknown/non-`File` handles return `STATUS_INVALID_HANDLE`. Volume read errors return `STATUS_DISK_FULL` or `STATUS_IO_ERROR`. Max 16 MiB (cap not exercised). No seek API; reads advance the handle offset. | `hello:FS_READ_OK`, `hello:STDIN_OK`, `conform:readfile_*`, `conform:ioerror_*` |
| `NtClose` (`0x03`) | Tested | Closes kernel-table handles (`0x200`+); removal bumps the slot's 16-bit generation, so the closed handle value is permanently stale and rejected by every handle lookup. The three standard handles (`0x100`–`0x102`) are accepted and remain valid. Unknown/stale handles return `STATUS_INVALID_HANDLE`. Handle values with any bit 32..63 set are rejected as invalid aliases and never resolve a live slot (TASK-06 review fix). Close-during-wait (TASK-06, deviation D10): closing a handle wakes every thread of the calling process blocked on a wait created from that handle with `STATUS_INVALID_HANDLE` (`WAIT_FAILED` + error 6 in Win32), so no waiter outlives the handle it was created from. | `conform:closehandle_*`, `conform:writefile_after_closehandle_std`, `conform:readfile_closed_handle`, `conform:lifecycle_stale_*`, `conform:lifecycle_double_close`, `conform:lifecycle_reuse_*`, `conform:lifecycle_close_*`, `conform:lifecycle_alias_*` |
| `NtAllocateVirtualMemory` (`0x04`) | Tested | `CURRENT_PROCESS` only. Requires `ZeroBits <= 16` (larger values rejected; not exercised). `AllocationType` may be `MEM_RESERVE`, `MEM_COMMIT` or both; other bits (`MEM_TOP_DOWN`, `MEM_RESET`, ...) return `STATUS_NOT_SUPPORTED` and an empty type returns `STATUS_INVALID_PARAMETER`. `MEM_COMMIT` without `MEM_RESERVE` requires an explicit base. `Protect` must be one of the six basic page protections (unknown → `STATUS_INVALID_PARAMETER`; `PAGE_EXECUTE_READWRITE` is rejected because W^X holds for user mappings); `PAGE_NOACCESS` maps without the user bit. Size 1..=256 MiB rounded up to pages. Base 0 searches `0x7000_0000..0x7F00_0000` at 64 KiB granularity for a range free in the VMA list and the page tables; an explicit base must be page-aligned, free and below the user limit. Reserve records the range without mapping; commit records demand-zero pages with the requested protection (a zeroed frame is materialized on first access, and syscall buffers are prefaulted the same way). Writes back base and size. | `hello:VALLOC_OK`, `conform:valloc_*`, `conform:valloc_roundtrip`, `conform:vm_*`, `conform:mem_churn_*`, `conform:mem_batch_*`, `conform:mem_proc_*` |
| `NtFreeVirtualMemory` (`0x05`) | Tested | `CURRENT_PROCESS` only. `MEM_RELEASE` requires `RegionSize == 0` and the reservation base: unmaps committed pages and removes the reservation. `MEM_DECOMMIT` requires a non-zero size and releases the pages while keeping the reservation. Non-zero release size, other free types, unrecorded bases and fixed kernel regions return `STATUS_INVALID_PARAMETER`. | `hello:VFREE_OK`, `conform:vfree_*`, `conform:vm_*`, `conform:mem_churn_free`, `conform:mem_batch_free`, `conform:mem_proc_free` |
| `NtDelayExecution` (`0x06`) | Partial | Negative interval = relative to now (rounded up to ≥1 PIT tick of 10 ms); positive = absolute tick count since boot; zero = immediate. Blocks the calling thread with a scheduler deadline (a `WaitObject` with no targets), so another runnable thread or process runs while it sleeps; the scheduler halts only when no thread is runnable. `Alertable` ignored (no APC delivery exists). The suite exercises the relative path via `Sleep(0)`/`Sleep(10)`; absolute/zero intervals are not exercised through Win32. | `conform` (Sleep survival in `check_threads`) |
| `NtQueryPerformanceCounter` (`0x07`) | Tested | Writes `TICKS * 100_000` (10 MHz virtual frequency derived from the 100 Hz PIT; 10 ms resolution) and frequency `10_000_000`. Either pointer may be null at the Nt level; the null-pointer corner is not exercised through `kernel32` (the wrapper always passes a local frequency). | `hello:QPC_OK`, `conform:qpc_first/second/monotonic` |
| `NtCreateThread` (`0x08`) | Tested | Shakilla-specific simplified thread creation. TID space exhaustion is rejected before any mapping changes. Maps a 1 MiB user stack (or requested page-aligned size, max 16 MiB — cap not exercised) as whole 1 MiB slots (`ceil(stack_size/1MiB)` slots) growing down from `0x4000_0000`, plus a TEB from the `0x6100_0000` pool (pool exhaustion not exercised). Writes the actual caller `pid` into the TEB's `ClientId.UniqueProcess`. A stack size near `u64::MAX` is rejected with `STATUS_INVALID_PARAMETER` (checked round-up, TASK-05); a stack/TEB range that overlaps an existing mapping is rejected with `STATUS_CONFLICTING_ADDRESSES` instead of silently overwriting it. The handle is installed before user-visible output writes; on any write failure the handle and mappings are rolled back (`ht::remove`, `unmap_and_free`) so no thread becomes schedulable without a delivered handle. Writes `ntdll!RtlUserThreadStart` as the thread return address; queues Ready or Suspended (`CREATE_SUSPENDED`); other flags return `STATUS_NOT_SUPPORTED`. `ThreadId` output pointer may be NULL (Win32 semantics). Start address must be a non-null user address. Returned handles are generation-tagged entries naming `(pid, tid)`. | `hello:THREAD_OK`, `conform:createthread_*`, `conform:createthread_null_tid`, `conform:mem_thread_*` |
| `NtExitThread` (`0x09`) | Tested | Marks the calling thread Exited, wakes every thread waiting on its handle system-wide through `sched::wake::wake_waiters` (single- and multi-object, including a parent's cross-process thread handle), schedules another thread of the same process. When the calling thread was the process's last live thread, the process itself terminates with the thread's exit code (K3): waiters on the process handle wake system-wide, and if no other process has a runnable thread the run ends. | `hello:THREAD_WAIT_OK`, every created thread in the suite |
| `NtWaitForSingleObject` (`0x0A`) | Tested | Waits on thread handles (Exited), event handles (signaled) and **process handles** (all target threads exited). Waitable handles are resolved at block time to stable targets (`Process(pid)`, `Thread{pid, tid}`, `Event{pid, handle}`), and wakeups are evaluated system-wide by `sched::wake::wake_waiters` (K3/TASK-06, including parent-owned cross-process child handles); all other/stale/non-waitable handle types return `STATUS_INVALID_HANDLE`. Timeout (NT convention, K2): null = infinite; negative = relative 100ns interval converted to ticks; zero = poll (return now); positive = absolute PIT ticks. `Alertable` ignored. Close-during-wait wakes the waiter with `STATUS_INVALID_HANDLE` (D10). Result-level `WAIT_OBJECT_0`/`WAIT_TIMEOUT`/`WAIT_FAILED` behavior is tested. | `hello:THREAD_WAIT_OK`, `hello:EVENT_OK`, `conform:wait_single_*` (incl. `wait_single_poll_*`), `conform:spawn_wait_process`, `conform:lifecycle_suspended_wait_*`, `conform:lifecycle_close_*` |
| `NtCreateFile` (`0x0B`) | Tested | Paths must resolve under `C:\Shakilla\` (case-insensitive; anything else → `STATUS_OBJECT_NAME_NOT_FOUND`). `OPEN_EXISTING` + `GENERIC_READ` opens read-only initramfs files. `CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/`TRUNCATE_EXISTING` + `GENERIC_WRITE` create/open files first in the block-backed FAT12 volume (when a disk is attached), falling back to the per-process writable in-memory filesystem (64 MiB per file, 4096 files). Create dispositions consult the read-only initramfs namespace first and never shadow it: `CREATE_NEW` on an existing name (writable or initramfs) → `STATUS_OBJECT_NAME_COLLISION`; other create dispositions on an initramfs name → `STATUS_ACCESS_DENIED`. Writable handles honor exactly the requested access: `readable`/`writable` reflect `GENERIC_READ`/`GENERIC_WRITE`, and reading a write-only handle returns `STATUS_ACCESS_DENIED`. `OPEN_EXISTING` searches initramfs first, then the volume, then the writable in-memory filesystem; writable files are never resolved by `OPEN_EXISTING` — reopen them with `OPEN_ALWAYS`. Write access without `FILE_SHARE_READ` → `STATUS_ACCESS_DENIED`. Desired access without read or write → `STATUS_ACCESS_DENIED`. UTF-16 name ≤ 512 units. No directories, security descriptors, EA or create options. | `hello:FS_OPEN_OK`, `conform:createfile_*` (4 rejection paths), `conform:writable_*` (create/write/read/reopen/collision/write-only denial), `conform:create_new_initramfs_shadow*`, `conform:create_always_initramfs_denied`, `conform:persist_*` |
| `NtQueryInformationFile` (`0x0C`) | Partial | `FileStandardInformation` (class 5, 24 bytes) and `FilePositionInformation` (class 4, 8 bytes) for initramfs, in-memory and volume files; other classes return `STATUS_INVALID_INFO_CLASS`; short buffers return `STATUS_BUFFER_TOO_SMALL`. Class 5 is exercised through `GetFileSizeEx`; class 4 has no Win32 wrapper and is not exercised. | `conform:getfilesizeex_*` |
| `NtYieldExecution` (`0x0D`) | Tested | Schedules another Ready thread; returns immediately (success) when the current thread is the only runnable one. | `conform:switchtothread` |
| `NtTls` (`0x0E`) | Tested | Custom per-thread TLS slot operations (`TLS_ALLOC`/`TLS_FREE`/`TLS_SET_VALUE`/`TLS_GET_VALUE`). Alloc grows the slot table for every existing thread; threads created later are sized to the current slot count. At most 256 slots per process (TASK-05 cap; exhaustion returns `STATUS_NO_MEMORY`). Invalid slots return `STATUS_INVALID_PARAMETER` for set/free; get on an unset or invalid slot returns NULL with success (deviation D5). | `hello:TLS_OK`, `conform:tls_*` |
| `NtCreateEvent` (`0x0F`) | Tested | Process-local event object; `ManualReset` and `InitialState` must be 0 or 1 (otherwise `STATUS_INVALID_PARAMETER`); `kernel32` normalizes Win32 `BOOL` arguments (nonzero = TRUE) before the call. No named events; the handle is process-local. | `conform:createevent*` |
| `NtSetEvent` (`0x10`) | Tested | Signals the event and wakes every thread blocked on the handle. Auto-reset events are consumed on signal even when no thread is waiting (deviation D4a). Signaling an invalid handle returns `STATUS_INVALID_HANDLE`. | `conform:setevent_*`, `conform:setevent_observable`, `conform:autoreset_consumed_without_waiter`, `hello:EVENT_OK` |
| `NtResetEvent` (`0x11`) | Tested | Clears the event state; observable through a subsequent wait that times out. Invalid handle → `STATUS_INVALID_HANDLE`. | `conform:resetevent_*`, `conform:resetevent_observable` |
| `NtResumeThread` (`0x12`) | Tested | Moves a `Suspended` thread to `Ready`. Thread handles carry `(pid, tid)`, so a parent resumes a suspended child's main thread through the handle it received from `NtCreateProcess` (TASK-06). Returns the **previous suspend count (0 or 1) as the NTSTATUS value** — Shakilla-specific, not a status code (deviation D7). Non-thread, stale and exited/unknown-thread handles return `STATUS_INVALID_HANDLE`. | `hello:RESUME_THREAD_OK`, `conform:resumethread_first_count/second_count/invalid`, `conform:lifecycle_suspended_resume_*`, `conform:lifecycle_terminate_resume_exited` |
| `NtWaitForMultipleObjects` (`0x13`) | Tested | Waits on 1..=64 **thread, event or process** handles (count 0 or >64 → `STATUS_INVALID_PARAMETER`). Every handle is resolved at block time to a stable target (`Thread{pid, tid}`, `Event{pid, handle}` or `Process(pid)`), including child process/thread handles owned by the caller; wrong-kind, stale or invalid handles fail with `STATUS_INVALID_HANDLE` before blocking, and the timeout pointer is validated before immediate satisfaction is evaluated. `WaitAll` waits for all; otherwise any one. Immediate satisfaction returns `WAIT_OBJECT_0` (WaitAll) or `WAIT_OBJECT_0 + index`. Timeout semantics follow K2 (negative = relative, zero = poll). `sched::wake::wake_waiters` re-evaluates every blocked waiter system-wide after signals, thread exits and process exits (K1 fixed); `WaitAll` resumes with `WAIT_OBJECT_0`, `WaitAny` with `WAIT_OBJECT_0 + first index`. Auto-reset events in a satisfied wait are consumed; close-during-wait wakes the waiter with `STATUS_INVALID_HANDLE` (D10). | `hello:WAIT_MULTI_OK`, `conform:wait_multiple_zero_count`, `conform:wmo_waitall_blocking`, `conform:wmo_waitany_blocking`, `conform:lifecycle_wmo_waitany_process`, `conform:lifecycle_wmo_waitall_process`, `conform:lifecycle_wmo_process_poll` |
| `NtAddVectoredExceptionHandler` (`0x14`) | Implemented | Registers a user-mode VEH handler; returns `STATUS_SUCCESS` (the address is not returned in the status slot — the truncation deviation D8 is resolved by TASK-05). The handler address must lie inside a loaded module image; anything else is `STATUS_INVALID_PARAMETER`. A fault raised while an exception is already being dispatched is fatal instead of recursive. Not exercised by the suite. Coverage requires a sample that registers a handler and triggers a user-mode fault. | — |
| `NtRemoveVectoredExceptionHandler` (`0x15`) | Implemented | Removes a registered handler. Not exercised. | — |
| `NtExceptionComplete` (`0x16`) | Implemented | Called by the VEH trampoline: `EXCEPTION_CONTINUE_EXECUTION` resumes, `EXCEPTION_CONTINUE_SEARCH` tries the next handler, anything else terminates the process. Not exercised. | — |
| `NtCreateProcess` (`0x17`) | Tested | Loads the `.exe` named by `ImagePath` (NUL-terminated UTF-16, at most 260 code units including NUL, ASCII only) from the caller's initramfs into a new address space and creates its main thread with TID 1. Path contract (TASK-06, `syscalls/image.rs`): optional `\??\` / `\\?\` prefix, optional drive designator `X:\`, optional `SHAKILLA/` prefix, `/` or `\` separators, case-insensitive, initramfs-relative forms such as `Apps/child.exe`; must end in `.exe` and must not contain empty, `.` or `..` components or extra colons; malformed paths return `STATUS_INVALID_PARAMETER`, missing entries return `STATUS_OBJECT_NAME_NOT_FOUND`. A NULL `ImagePath` selects the documented default `Apps/child.exe`. Only `CREATE_PROCESS_SUSPENDED` is accepted (other flags → `STATUS_NOT_SUPPORTED`); the main thread starts `Ready` or `Suspended` accordingly. Output pointers are validated before any allocation; at most 64 processes exist (TASK-05 cap). Both the process handle and the optional thread handle (naming `(child_pid, 1)`) are installed in the **caller's** handle table, generation-tagged and usable from the parent to poll, wait, resume and terminate the child (TASK-06 resolves the old D1 limitation). Any failure after address-space allocation destroys the space and removes both handles; the process is published in the table only after all output writes succeed. | `conform:spawn_*`, `run` (`CHILD_OK`), `conform:lifecycle_image_*`, `conform:lifecycle_suspended_*`, `conform:lifecycle_terminate_*`, `conform:lifecycle_wmo_*`, `conform:lifecycle_spawn_cycle_*`, `conform:mem_proc_*` |
| `NtTerminateProcessEx` (`0x18`) | Tested | Terminates a process by a process handle in the caller's own handle table (TASK-05 ownership check). Thread, event, file, registry, stale and unknown handles return `STATUS_INVALID_HANDLE`. An already-exited target returns `STATUS_SUCCESS`. The target's exit status is recorded, every target thread becomes `Exited`, and `sched::wake::wake_waiters` wakes all waiters system-wide (single- and multi-object, process and thread handles); terminating the caller routes through the same path as `NtTerminateProcess(CURRENT_PROCESS)` (K3). Target resources are reclaimed by `syscalls::reap` after the next scheduler CR3 switch. Exposed through `kernel32!TerminateProcess` (and the `ntdll` stub added in the K-fix batch). | `conform:lifecycle_terminate_process`, `conform:lifecycle_terminate_wrong_kind`, `conform:lifecycle_terminate_process_signaled`, `conform:lifecycle_terminate_thread_signaled`, `conform:lifecycle_terminate_stale` |
| `NtQueryDirectoryFile` (`0x19`) | Implemented | Enumerates the writable in-memory filesystem as `FILE_NAMES_INFORMATION` (class 9) through writable file handles; other classes → `STATUS_INVALID_INFO_CLASS`. Names are the stored keys (relative to `C:\Shakilla\`, uppercase). No Win32 wrapper; not exercised. | — |
| `NtCreateKey` (`0x1A`) | Implemented | Creates or opens a key in the per-process in-memory registry (flat store, ≤1024 keys, ≤256 UTF-16 units per path/value, case-insensitive normalized). The only output is the handle written through `PHANDLE` (the contract has no IOSB). The `UNICODE_STRING` buffer is range-validated before reading (TASK-05). No Win32 wrapper; not exercised. | — |
| `NtSetValueKey` (`0x1B`) | Implemented | Writes a UTF-16 value; name and data buffers are range-validated (TASK-05). No IOSB in the contract. MVP quirk: the value is stored under the **value name** in the same flat store, not under `key\value_name`. Not exercised. | — |
| `NtQueryValueKey` (`0x1C`) | Implemented | Reads a value back by name; missing name → `STATUS_OBJECT_NAME_NOT_FOUND`; short buffer → `STATUS_BUFFER_TOO_SMALL`; the byte count is written to the `PULONG ResultLength` argument (TASK-05). Not exercised. | — |
| `NtSetThreadPriority` (`0x1E`) | Tested | Sets a thread's base priority in the Windows 0..31 space (clamped). The handle is `CURRENT_THREAD` or a generation-tagged thread handle; wrong-kind, stale and exited-thread handles return `STATUS_INVALID_HANDLE`. Higher priorities are selected first by the scheduler; equal priorities rotate round-robin. | `hello:PRIORITY_OK` |
| `NtSetInformationFile` (`0x1D`) | Partial | `FilePositionInformation` (class 4, 8 bytes): sets the absolute read/write byte offset of an opened file handle (seek). Works for initramfs, in-memory and volume files. Other classes return `STATUS_INVALID_INFO_CLASS`; short buffers return `STATUS_BUFFER_TOO_SMALL`. No Win32 wrapper; `kernel32!SetFilePointer` wraps it (FILE_BEGIN / FILE_CURRENT / FILE_END). Not exercised directly; exercised through `conform:persist_*`. | — |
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
| `STATUS_DISK_FULL` | 112 (`ERROR_DISK_FULL`) |
| `STATUS_IO_ERROR` | 21 (`ERROR_DEVICE_NOT_READY` analog) |
| anything else (e.g. `STATUS_OBJECT_NAME_NOT_FOUND`, `STATUS_OBJECT_NAME_COLLISION`, `STATUS_TIMEOUT` as an error) | 317 (`ERROR_MR_MID_NOT_FOUND`) |

| API | Status | Behavior, flags and constraints | Evidence |
| --- | --- | --- | --- |
| `ExitProcess` | Tested | `NtTerminateProcess(CURRENT_PROCESS, code)`; code 0 prints `USER_EXIT_OK`, exits QEMU with 33. Never returns. | `run` |
| `TerminateProcess` | Tested | `CURRENT_PROCESS` (`-1`) calls `NtTerminateProcess(CURRENT_PROCESS, code)` directly (success path ends the run; guarded, unexercised in passing runs). Any other value resolves as a real process handle in the caller's table through `NtTerminateProcessEx` (TASK-06): success terminates the child and returns `TRUE` with error 0; invalid, stale and wrong-kind handles return `FALSE` with `ERROR_INVALID_HANDLE` (6). | `conform:lifecycle_terminate_*`, `conform:terminateprocess_invalid` |
| `GetCommandLineW` | Tested | Reads TEB `+0x60` → PEB `+0x20` → `ProcessParameters.CommandLine` (`+0x70`, header) → `.Buffer` (`+0x78`); returns UTF-16 `"hello.exe"`. | `hello:CMDLINE_OK` |
| `GetCurrentProcess` | Tested | Pseudo handle `-1`. | `conform:getcurrentprocess_pseudo` |
| `GetCurrentThread` | Tested | Pseudo handle `-2`. | `conform:getcurrentthread_pseudo` |
| `GetCurrentProcessId` | Tested | Low 32 bits of TEB `ClientId.UniqueProcess` (`1`). | `hello:IDS_OK` |
| `GetCurrentThreadId` | Tested | Low 32 bits of TEB `ClientId.UniqueThread` (`1`). | `hello:IDS_OK` |
| `GetLastError` / `SetLastError` | Tested | TEB `LastErrorValue` at `gs:[0x68]`; round-trip tested. Successful wrapper calls clear it to 0. | `conform:setlasterror_roundtrip`, `conform:*_clears_error` |
| `GetStdHandle` | Tested | Maps `-10`/`-11`/`-12` to `0x100`/`0x101`/`0x102`; other values return `INVALID_HANDLE_VALUE` with error 6. | `conform:getstdhandle_*` |
| `QueryPerformanceCounter` | Tested | Wraps `NtQueryPerformanceCounter`; `TRUE`/`FALSE` + last error; monotonic within a run. | `hello:QPC_OK`, `conform:qpc_*` |
| `Sleep` | Partial | `0` returns immediately; otherwise blocks ≥1 PIT tick (10 ms granularity, deviation D9). Another Ready thread runs while sleeping. | `conform` (Sleep survival) |
| `VirtualAlloc` | Tested | Wraps `NtAllocateVirtualMemory` with `ZeroBits = 0`; returns the base or `0` + last error (87/50 paths tested). Supports reserve-only, partial commit and reserve+commit; `PAGE_EXECUTE_READWRITE` is rejected (W^X), `PAGE_EXECUTE_READ` works. | `hello:VALLOC_OK`, `conform:valloc_*`, `conform:vm_*`, `conform:mem_churn_*`, `conform:mem_batch_*` |
| `VirtualFree` | Tested | Wraps `NtFreeVirtualMemory`; `MEM_RELEASE` with size 0 and `MEM_DECOMMIT` with a non-zero size. | `hello:VFREE_OK`, `conform:vfree_*`, `conform:vm_*`, `conform:mem_churn_free`, `conform:mem_batch_free` |
| `WriteFile` | Tested | Console handles → COM1; writable-file handles → writable FS; everything else fails with error 6. Stores bytes written; zero-length writes succeed. | `conform:writefile_*`, all marker output |
| `WriteConsoleA` | Tested | Forwards to `WriteFile` for console handles; ANSI only, console modes ignored. | `conform:writeconsolea_*` |
| `CreateThread` | Tested | Wraps `NtCreateThread`; flags `0` or `CREATE_SUSPENDED` only; NULL start → error 87; other flags → error 50; `lpThreadId` optional. | `hello:THREAD_OK`, `conform:createthread_*`, `conform:mem_thread_*` |
| `CreateProcessA` | Tested | Wrapper around `NtCreateProcess`: forwards `CreationFlags` (`0` or `CREATE_SUSPENDED`) and converts a non-NULL ANSI `lpApplicationName` to the UTF-16 path contract; NULL selects the default `Apps/child.exe`. An ANSI path longer than 259 characters is rejected with `ERROR_FILENAME_EXCED_RANGE` (206) instead of being truncated (TASK-06 review fix). Command line, attributes, environment, current directory and startup info are ignored. Fills the 24-byte `PROCESS_INFORMATION` when provided: `hProcess` and `hThread` both live in the caller's handle table (TASK-06), `hThread` names the child's main thread and can be polled, waited on, resumed and terminated; `dwProcessId` is the child PID and `dwThreadId` is 1. Returns `TRUE` + error 0 on success, `FALSE` + translated error on path/flag/limit failure. | `conform:spawn_create`, `conform:spawn_process_handle`, `conform:spawn_process_id`, `conform:spawn_thread_id`, `conform:lifecycle_image_*`, `conform:lifecycle_image_too_long`, `conform:lifecycle_suspended_*`, `conform:lifecycle_spawn_cycle_*`, `conform:mem_proc_*` |
| `ExitThread` | Tested | Wraps `NtExitThread`; never returns. | every created thread |
| `WaitForSingleObject` | Tested | Thread, event and **process** handles; `WAIT_OBJECT_0`, `WAIT_TIMEOUT` or `WAIT_FAILED` + last error (6 for bad/stale handles). K2: the wrapper sends a negative relative timeout (`ms × 10000` negated), so finite timeouts are relative and zero polls. Cross-process child process/thread handles and close-during-wait (D10) are covered by the lifecycle checks. | `hello:THREAD_WAIT_OK`, `hello:EVENT_OK`, `conform:wait_single_*` (incl. poll checks), `conform:spawn_wait_process`, `conform:lifecycle_suspended_wait_*`, `conform:lifecycle_close_*` |
| `SwitchToThread` | Tested | Wraps `NtYieldExecution`; returns `TRUE`. | `conform:switchtothread` |
| `CreateFileA` | Tested | ANSI paths (≤259 chars; longer or NULL → error 123); maps to `NtCreateFile`. No `CreateFileW`, security attributes, templates or write access to initramfs files. | `hello:FS_OPEN_OK`, `conform:createfile_*`, `conform:writable_*` |
| `ReadFile` | Tested | Works for opened initramfs/writable handles and stdin (COM2); EOF returns `TRUE` + 0 bytes (deviation D4). | `hello:FS_READ_OK`, `hello:STDIN_OK`, `conform:readfile_*` |
| `CloseHandle` | Tested | Wraps `NtClose`. | `conform:closehandle_*` |
| `GetFileSizeEx` | Tested | Wraps class 5 and returns `EndOfFile`; NULL pointer → error 87; invalid handle → error 6. | `conform:getfilesizeex_*` |
| `SetFilePointer` | Partial | Wraps `NtSetInformationFile` class 4 (`FilePositionInformation`). `FILE_BEGIN` sets absolute offset from start; `FILE_CURRENT` adds to current offset (may be negative down to 0); `FILE_END` adds to end of file. Returns the new 32-bit file pointer or `0xFFFFFFFF` (`INVALID_SET_FILE_POINTER`) on failure. Not exercised directly; exercised through `conform:persist_*`. | — |
| `TlsAlloc` / `TlsFree` / `TlsSetValue` / `TlsGetValue` | Tested | Wrap `NtTls`. `TlsFree`/`TlsSetValue` on invalid slots → error 87; `TlsGetValue` on unset/invalid slots → NULL (deviation D5). | `hello:TLS_OK`, `conform:tls_*` |
| `CreateEventA` / `CreateEventW` | Tested | Wrap `NtCreateEvent`; name parameter ignored (no named events). Win32 `BOOL` parameters are normalized by the wrapper (any nonzero value is TRUE); the strict 0/1 validation remains at the Nt level for direct native callers. | `conform:createevent*`, `conform:createevent_nonzero_*` |
| `SetEvent` / `ResetEvent` | Tested | Wrap `NtSetEvent`/`NtResetEvent`; observable through waits; invalid handle → error 6. | `conform:setevent_*`, `conform:resetevent_*` |
| `SetThreadPriority` | Tested | Maps `THREAD_PRIORITY_*` to a base priority in the normal priority class (IDLE=1, LOWEST=6, BELOW_NORMAL=7, NORMAL=8, ABOVE_NORMAL=9, HIGHEST=10, TIME_CRITICAL=15; other relative values clamp to 1..15) and calls `NtSetThreadPriority`. No priority classes yet. | `hello:PRIORITY_OK` |
| `ResumeThread` | Tested | Wraps `NtResumeThread`; works on the caller's own thread handles and on the parent-owned handle of a suspended child's main thread (TASK-06). Returns the previous suspend count (0 or 1) or `0xFFFFFFFF` + error 6 for invalid/stale/exited-thread handles. | `conform:resumethread_*`, `conform:lifecycle_suspended_resume_*`, `conform:lifecycle_terminate_resume_exited` |
| `WaitForMultipleObjects` | Tested | Wraps `NtWaitForMultipleObjects`; returns `WAIT_OBJECT_0 + index` (any), `WAIT_OBJECT_0` (all), `WAIT_TIMEOUT` or `WAIT_FAILED`. Immediate-satisfaction and blocking cases tested (K1). Thread, event and process handles are accepted, including child process/thread handles owned by the caller in mixed sets (`lifecycle_wmo_*`); invalid count maps to error 87. | `hello:WAIT_MULTI_OK`, `conform:wait_multiple_zero_count`, `conform:wmo_waitall_blocking`, `conform:wmo_waitany_blocking`, `conform:lifecycle_wmo_*` |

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
| D4a | Auto-reset events are consumed on signal even with no waiter; Windows keeps them signaled until a waiter consumes it. With multiple waiters, one signal releases all. | `kernel/src/sched/wake.rs`, `kernel/src/syscalls/events.rs` (`wake_waiters`, `consume_auto_reset`) | Yes (`conform:autoreset_consumed_without_waiter`) |
| D5 | `TlsGetValue` on an unset or invalid slot returns NULL with success; Windows sets `ERROR_INVALID_PARAMETER` (87) for invalid slots. | `kernel/src/syscalls/tls.rs` | Result only (`conform:tls_getvalue_invalid_slot`) |
| D6 | `STATUS_OBJECT_NAME_NOT_FOUND` and `STATUS_OBJECT_NAME_COLLISION` map to Win32 317; Windows maps them to 2/3/183 via `FormatMessage`. `OPEN_EXISTING` never resolves writable-FS files (reopen with `OPEN_ALWAYS`). | `kernel32/src/lib.rs`, `kernel/src/syscalls/files.rs` | Yes (`conform:createfile_missing_file_error`, `conform:writable_create_new_collision_error`) |
| D7 | `NtResumeThread` returns the previous suspend count (0/1) as the NTSTATUS value; NTSTATUS values are not used this way on Windows. | `kernel/src/syscalls/threads.rs` | Yes (`conform:resumethread_first_count/second_count`) |
| D8 | ~~`NtAddVectoredExceptionHandler` returns the handler address truncated to the 32-bit status slot.~~ **Resolved by TASK-05**: the syscall now returns `STATUS_SUCCESS`; `NtRemoveVectoredExceptionHandler` identifies the handler by its address argument. | `kernel/src/syscalls/exceptions.rs` | No (VEH unexercised) |
| D9 | `Sleep` granularity is the 10 ms PIT tick, minimum one tick. | `kernel32/src/lib.rs`, `kernel/src/syscalls/time.rs` | No (timing not asserted) |
| D10 | Close-during-wait: closing a handle wakes every thread of the calling process blocked on a wait created from that handle with `STATUS_INVALID_HANDLE`; Windows keeps the blocked wait's object reference until the object is signaled. | `kernel/src/syscalls/io.rs`, `kernel/src/syscalls/waits.rs` | Yes (`conform:lifecycle_close_*`) |
| D11 | No object reference counting: handles are process-local, generation-tagged table entries, and blocking waits store resolved targets (`Process(pid)`, `Thread{pid,tid}`, `Event{pid,handle}`) instead of adding references. An exited process stays as a zombie entry (resources already released) while any handle or blocked wait still names its PID; the entry is dropped by `syscalls::reap` when the last reference disappears. | `kernel/src/sched/wake.rs`, `kernel/src/syscalls/reap.rs` | Indirectly (`conform:lifecycle_spawn_cycle_*`, `conform:lifecycle_terminate_stale`) |

## Known defects (not fixed by this task)

| # | Defect | Evidence | Owner |
| --- | --- | --- | --- |
| K1 | ~~Threads blocked in `NtWaitForMultipleObjects` are never woken~~ **Fixed (K-fix batch, generalized by TASK-06):** `sched::wake::evaluate` evaluates every waiter — single- and multi-object — immutably; `wake_waiters` collects the threads to wake system-wide (WaitAll: all satisfied; WaitAny: any satisfied, resume value `WAIT_OBJECT_0 + first index`) and then applies the state changes, covering events, thread exits and process exits across processes. | `kernel/src/sched/wake.rs` (`evaluate`, `wake_waiters`); TASK-02 audit V-02 symptom, TASK-03 RAX-convention root cause | done |
| K2 | ~~Wait timeout sign convention (D2/D3)~~ **Fixed (K-fix batch):** negative = relative interval, zero = poll, positive = absolute ticks (NT convention); `kernel32` sends negative relative values. | `kernel32/src/threads.rs`, `kernel/src/syscalls/waits.rs` | done |
| K3 | ~~`CreateProcessA`/`NtCreateProcess` dormant: child process lifecycle undefined~~ **Fixed (K-fix batch and TASK-06):** `NtTerminateProcess(CURRENT_PROCESS)` terminates only the calling process, process handles are waitable via `NtWaitForSingleObject` and `NtWaitForMultipleObjects`, `NtTerminateProcessEx` is exported and tested, `CreateProcessA` forwards flags and validates image paths, and the last-thread `NtExitThread` auto-terminates its process. TASK-06 resolved the remaining scope: cross-process child thread handles are installed in the parent's table (old D1 limitation gone), suspended children can be resumed from the parent, multi-object waits mix process/thread/event handles, and exited processes are reclaimed once unreferenced (`LIFECYCLE_OK`). | `kernel/src/syscalls/{process,processes,image,waits,reap}.rs`, `kernel/src/sched/wake.rs`, `kernel/src/win/handles.rs`, TASK-02 audit V-03 | done |
| K4 | ~~TLS-callback path implemented but unverified~~ **Resolved by TASK-04 phase 3:** `Apps/tls_fixture.exe` is a hand-built image (generated deterministically by `xtask/src/tls_fixture/`, self-validated with `shakilla-pe`) carrying a two-callback TLS directory. The chain now runs on both entry paths (boot `IRETQ` and `NtCreateProcess` `SYSRET` frame restore); because `SYSRET` clobbers RCX, the kernel enters through ntdll's `RtlTlsStartThunk` (RCX = DllHandle, RDX = reason, R8 = Reserved rebuilt from R10/R9). The fixture verifies chain order and registers itself and prints the required marker `TLS_CALLBACK_OK` (`TLS_CALLBACK_FAIL` / `TLS_CALLBACK_BAD_ORDER` fail the run). | `kernel/src/loader/tls.rs`, `crates/wincompat/ntdll/src/lib.rs`, `xtask/src/tls_fixture/`, `conform:tls_fixture_*`, TASK-02 audit V-01 | done |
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
- PE features: forwarded exports (rejected), delay-load imports, bound
  imports, load-configuration and .NET CLI-header directories (images
  carrying them are rejected — TASK-04), resources, manifests, COM, TLS
  directory data (callbacks are chained and verified end-to-end by
  `Apps/tls_fixture.exe` — K4 resolved), SEH frame-based exception handling
  and stack unwinding (only vectored handlers exist), DLL load notifications.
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
| Section raw ranges and section ends validated against file and `SizeOfImage` | Enforced (parser, TASK-04) |
| Section overlap, optional-header size and data-directory count consistency | Rejected (`OverlappingSections`, `InvalidOptionalHeader`, TASK-04) |
| Headers and section raw data mapping | Supported |
| BSS tails and zero-filled pages | Supported (zeroed frames) |
| Base relocations `ABSOLUTE`, `HIGHLOW`, `DIR64` (≤4096 blocks, targets must lie inside the image) | Supported; other types fail; DIR64 application verified end-to-end (fallback-base fixture load) |
| Preferred base honored when page-aligned, in the user range (≥1 GiB) and free | Yes |
| Fallback window when the preferred base is occupied | `0x1_0000_0000..0x3_0000_0000` (1..3 GiB), 64 KiB steps; requires a relocation directory |
| Import resolution by name (hint/name table) and ordinal (thunk bit 63) | Supported against already loaded modules, case-insensitive base name; ≤512 descriptors, ≤65 536 thunks per descriptor, names ≤256 bytes; by-name verified end-to-end (fixture + child samples) |
| Forwarded exports | Rejected (`exports: forwarded exports are not supported`) |
| Delay-load imports (13), bound imports (11), load configuration (10), .NET CLI header (14) | Rejected — an image carrying a non-empty entry fails the load before mapping (TASK-04) |
| TLS directory / callbacks | Chained before the entry point on both entry paths (boot `IRETQ` and child `SYSRET` frame restore) via ntdll's `RtlTlsStartThunk`; verified end-to-end by `Apps/tls_fixture.exe` (`TLS_CALLBACK_OK`) — K4 resolved |
| Section protections | Executable from `IMAGE_SCN_MEM_EXECUTE`, writable from `IMAGE_SCN_MEM_WRITE`, otherwise user read-only + NX; RWX sections rejected (W^X at parse time plus a page-level gate in `map.rs`, TASK-04) |

Image facts for the initramfs images (llvm-readobj evidence, TASK-03/04
verification):

| Image | ImageBase | Base relocation table | TLS directory |
| --- | --- | --- | --- |
| `ntdll.dll` | `0x180000000` | none — loadable only at its preferred base | none |
| `kernel32.dll` | `0x180200000` | none — loadable only at its preferred base | none |
| `Apps/hello.exe` | `0x140000000` | present (1 block) | none |
| `Apps/child.exe` | `0x150000000` | none — loadable only at its preferred base | none |
| `Apps/tls_fixture.exe` | `0x180000000` (deliberately collides with `ntdll.dll`) | present (1 block, `DIR64`) — always loaded through the fallback window with the relocation applied | present (2 callbacks, size `0x28`) |

The four compiler-built images load at their preferred bases in the fixed
boot order (`ntdll.dll` → `kernel32.dll` → `Apps/hello.exe`). The TLS
fixture is generated per build (not a compiler output) and is spawned by the
conformance suite; its base collision makes every test run exercise the
loader's fallback search and `apply_relocations` path.

## Environment and process contract

- One initial process (PID 1) with a main thread (TID 1) and user-created
  threads (TID 2 and above). Threads share the process address space.
- Process identity is a stable PID (`NEXT_PID`); handles name objects by PID or
  `(pid, tid)`, never by process-table index. Process states are derived from
  the thread states: runnable while any thread is `Ready`/`Running`, exited
  once every thread is `Exited` (the exit status is recorded from the
  terminating syscall). Thread states are `Running`, `Ready`, `Suspended`,
  `Blocked` and `Exited`; `NtResumeThread` moves `Suspended → Ready`, `block`
  moves `Running → Blocked`, wakeups move `Blocked → Ready`, and process
  termination marks every thread `Exited`.
- Handle table (TASK-06): per-process slots keyed by `0x200 + index` in the low
  16 bits with a 16-bit generation in the high bits. Closing a handle removes
  the object and advances the slot generation, so a closed value never resolves
  again; reusing the slot yields a different handle value. Duplicate close,
  stale wait/signal/resume/terminate and non-waitable handles return
  `STATUS_INVALID_HANDLE`. `NtCreateProcess` installs both the process handle
  and the optional main-thread handle in the caller's table. Close-during-wait
  wakes same-process waiters with `STATUS_INVALID_HANDLE` (D10).
- Wait targets are resolved at block time (`Process(pid)`, `Thread{pid, tid}`,
  `Event{pid, handle}`), and `sched::wake::wake_waiters` re-evaluates every
  blocked thread system-wide after event signals, thread exits and process
  exits. A blocked `WaitAny` resumes with `WAIT_OBJECT_0 + first satisfied
  index`; `WaitAll` resumes with `WAIT_OBJECT_0`; timeout/poll waits resume
  with `STATUS_TIMEOUT`; a delay wait resumes with `STATUS_SUCCESS`.
- Reclamation (TASK-06): an exited process is a zombie. `syscalls::reap` runs
  after every syscall once the scheduler has switched CR3 away from the exited
  process: it frees the PML4 slot-0 page-table subtree and every user frame
  (`memory/teardown.rs::destroy_space`), clears the process's allocations,
  modules and handle table, then removes the table entry when no handle
  (`Process`/`Thread`) and no blocked wait target still names its PID. This is
  what lets the suite run 65 spawn/wait/close cycles against the 64-process cap.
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
  `conformance.c`, `conformance_fs.c`, `conformance_proc.c` and
  `conformance_mem.c`. It exercises the smoke-test markers (`HELLO_PE_OK`,
  `CMDLINE_OK`, `VALLOC_OK`, `VFREE_OK`, `QPC_OK`, `IDS_OK`, `THREAD_OK`,
  `THREAD_WAIT_OK`, `FS_OPEN_OK`, `FS_READ_OK`, `EVENT_OK`, `TLS_OK`,
  `RESUME_THREAD_OK`, `WAIT_MULTI_OK`, `STDIN_OK`, `USER_EXIT_OK`) and the
  conformance suite (`CONFORM_ALL_OK` / `CONFORM_FAIL <name>`).
  `conformance_proc.c` adds the TASK-06 lifecycle checks (handle generations,
  stale/closed/reused handles, image-path validation, process/thread handle
  lifecycle, suspended-child resume, termination, process handles in
  multi-object waits, close-during-wait and 65 spawn/wait/close cycles) and
  prints `LIFECYCLE_OK` when they pass. `conformance_mem.c` adds the TASK-10
  memory stress checks (VirtualAlloc/VirtualFree churn and zero-fill/content
  round-trips, small-stack thread create/wait/close cycles and child
  create/wait/close cycles with live parent allocations) and prints
  `MEM_STRESS_OK` when they pass. The kernel boot self-test prints
  `MEM_SELFTEST_OK` before user mode starts.
  `Apps/child.exe` ships in the initramfs and is spawned by the process
  lifecycle checks; the child prints `CHILD_OK` before exiting. The
  `TLS_CALLBACK_OK` marker is printed by `Apps/tls_fixture.exe`, the
  hand-built two-callback TLS fixture spawned by `conform:tls_fixture_*`
  (TASK-04 phase 3, closes K4). hello.c's own `TlsCallback` (registered via
  `.CRT$XLB`) remains dormant because the MinGW build produces no PE TLS
  directory.

## Verification

`cargo run -p xtask -- test` (and `--firmware uefi`) requires every marker in
`REQUIRED_MARKERS` (`xtask/src/qemu/mod.rs`):

```
KERNEL_OK, CPU_INFO_OK, CLOCK_OK, CLOCK_FALLBACK_OK, BENCH_SELFTEST_OK,
BLOCK_IO_OK, STORAGE_BENCHMARK_OK, META_OK, FASTMEM_OK, SMP_SCALE_OK,
MEM_SELFTEST_OK, TELEMETRY_OK, TRACE_OK, HELLO_PE_OK, MEM_STRESS_OK,
VM_REGION_OK, DEMAND_ZERO_OK, CMDLINE_OK, VALLOC_OK, VFREE_OK, QPC_OK,
IDS_OK, THREAD_OK, THREAD_WAIT_OK, FS_READ_OK, EVENT_OK, RESUME_THREAD_OK,
TLS_OK, WAIT_MULTI_OK, PREEMPT_OK, FPU_OK, PRIORITY_OK, THREAD_STRESS_OK,
CONFORM_ALL_OK, LIFECYCLE_OK, CHILD_OK, TLS_CALLBACK_OK, FS_PERSIST_OK,
FS_DISK_FULL_OK, FS_IO_ERROR_OK, USER_EXIT_OK, UVC_SELFTEST_OK,
UVC_NEGOTIATE_OK, UVC_CONSUMER_OK, UVC_MJPEG_OK, USB_DESCRIPTOR_SELFTEST_OK,
USB_ENUMERATION_OK, XHCI_OK, XHCI_HID_INPUT_OK, DRIVER_MODEL_OK,
IRQ_TIMEOUT_OK, VIRTIO_BLK_OK, VIRTIO_NET_OK, NETWORK_TEST_OK,
POWER_DISCOVERY_OK, SLEEP_PATH_OK, RESTART_PATH_OK, DRIVER_SUSPEND_RESUME_OK,
BOOT_MENU_OK, AHCI_OK, NVME_OK, FRAMEBUFFER_OK, AUDIO_OK, MSI_OK
```

and rejects failure markers (`KERNEL PANIC`, `INIT FAILED`, `BOOT FAILED`,
`CLOCK_FAIL`, `MEM_SELFTEST_FAIL`, `BLOCK_IO_FAIL`, `STORAGE_BENCHMARK_FAIL`,
`MEM_STRESS_FAIL`, `VM_REGION_FAIL`, `DEMAND_ZERO_FAIL`, `TELEMETRY_FAIL`,
`TRACE_FAIL`, `USER_EXCEPTION`, `KERNEL EXCEPTION`, `USER_EXIT_FAILURE`,
`STDIN_FAIL`, `RESUME_THREAD_FAIL`, `WAIT_MULTI_FAIL`, `PREEMPT_FAIL`,
`FPU_FAIL`, `PRIORITY_FAIL`, `THREAD_STRESS_FAIL`, `CHILD_SPAWN_FAIL`,
`CHILD_FAIL`, `TLS_CALLBACK_FAIL`, `TLS_CALLBACK_BAD_ORDER`,
`TLS_CALLBACK_LEA_BAD`, `TLS_CALLBACK_LEA_TRUNC`, `CONFORM_FAIL`,
`USB_DESCRIPTOR_SELFTEST_FAIL`), requiring QEMU exit code 33. The stdin scenario
additionally prints `STDIN_READY` before the injected byte and `STDIN_OK`
after it. Before releasing the COM2 byte, the injector sends `sendkey h` over
the QEMU monitor; the xHCI HID interrupt-IN completion path prints
`XHCI_HID_INPUT_OK` once the report is decoded.

The conformance suite prints one `CONFORM_ALL_OK` marker when every named
check passes and one `CONFORM_FAIL <name> [err=<got> want=<want>]` line per
failed check; the check names above are the stable evidence identifiers for
this matrix. Both firmwares must pass for a Tested claim to stand; the
verification runs for the current matrix revision are recorded in the TASK-03
task file and audit record under `docs/internal/`.

This is the only claim of working behavior; anything not covered by the code
paths and tests above is unimplemented or unverified.

## Planned APIs (not yet implemented)

The following Win32/NT APIs are specified in internal task documents (TASK-15,
TASK-24, TASK-25, TASK-33, TASK-34, TASK-39, TASK-43, TASK-49) but have no
kernel handler, DLL export, or automated test yet. They are listed here for
transparency; none are claimed as working.

### Power management APIs (TASK-15 / TASK-24 / TASK-25 / TASK-49)

| API | Planned behavior | Owner | Status |
| --- | --- | --- | --- |
| `SetThreadExecutionState` | Thread execution-state flag to prevent idle sleep; maps to TASK-15 sleep primitives. | TASK-25 | Planned |
| `SetSuspendState` | Sleep/hibernate (tidur): flush storage, enter ACPI sleep state (S1/S3), wake on event. | TASK-25 | Planned |
| `LockWorkStation` | Workstation lock (kunci): lock screen, require re-authentication to unlock, no sleep/restart side effects. | TASK-24 | Planned |
| `ExitWindowsEx` / `InitiateSystemShutdownEx` | Restart/shutdown: flush dirty pages, invoke ACPI/PCI reset for clean reboot. | TASK-25 / TASK-49 | Planned |

### Time / date / calendar APIs (TASK-25 / TASK-33)

| API | Planned behavior | Owner | Status |
| --- | --- | --- | --- |
| `GetLocalTime` / `GetSystemTime` | Current date/time in local or UTC; RTC-backed. | TASK-25 | Planned |
| `SetLocalTime` / `SetSystemTime` | Set date/time; requires appropriate privilege. | TASK-25 | Planned |
| `GetTimeZoneInformation` / `SetTimeZoneInformation` | Time-zone database; UTC↔local conversion (FILETIME/SYSTEMTIME semantics). | TASK-25 | Planned |
| `GetSystemTimePreciseAsFileTime` | High-resolution current time; aligned to wall-clock for telemetry (TASK-17). | TASK-25 | Planned |

### Monitoring & control APIs (TASK-39 / TASK-43)

| API | Planned behavior | Owner | Status |
| --- | --- | --- | --- |
| `NtQuerySystemInformation` (extended) | CPU/GPU/fan/temperature/memory/disk/network metrics for monitoring dashboard. | TASK-39 | Planned |
| Health scan / report trigger | Manual health scan, health report generation, alert thresholds. | TASK-43 | Planned |
| Security status query | Antivirus/firewall/patch/integrity status; chassis intrusion, TPM, secure boot. | TASK-39 / TASK-43 | Planned |

### Location APIs (TASK-34)

| API | Planned behavior | Owner | Status |
| --- | --- | --- | --- |
| Location on/off toggle | User-controlled location services; no collection without explicit consent. | TASK-34 | Planned |
| Per-app location permission | Grant/deny location access per application. | TASK-34 | Planned |
| Location provider selection | GPS / Wi-Fi / cell / IP provider selection; location icon in taskbar when active. | TASK-34 | Planned |

### Default app: Notepad/TXT editor (TASK-22)

| API | Planned behavior | Owner | Status |
| --- | --- | --- | --- |
| WinRust Notepad/TXT editor | Plain text `.txt` create/view/edit; default `.txt` file handler. | TASK-22g | Planned |

All planned APIs above follow the same documentation convention as the
implemented matrix: behavior, flags, constraints and evidence are stated
exactly, and nothing is claimed as working until a kernel handler, DLL export
and automated test exist.
