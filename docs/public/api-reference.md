# Windows Compatibility Matrix

This matrix is deliberately conservative: an API is "Working" only if it was
exercised from ring 3 in the QEMU test suite, or directly corresponds to a
working kernel path. "Implemented (untested)" means the kernel handler and
`ntdll` stub exist but the automated test suite does not exercise them.
Anything untested or stubbed is marked as such.

## User-mode DLLs

| Module | Preferred base | Purpose |
| --- | --- | --- |
| `ntdll.dll` | `0x180000000` | Native API syscall stubs + `RtlExitUserProcess` |
| `kernel32.dll` | `0x180200000` | Win32 wrappers over `ntdll.dll` (imports via raw-dylib) |

Both are `no_std` Rust `cdylib` PE32+ images linked with `/NOENTRY`,
`/NODEFAULTLIB` and an explicit `/BASE`. Exports come from
`#[unsafe(no_mangle)] pub extern "system"` functions. Higher-level DLLs must
call `ntdll.dll`; only `ntdll.dll` executes `syscall`.

## `ntdll.dll` exports

| Export | Status | Notes |
| --- | --- | --- |
| `NtTerminateProcess` | Working | `CURRENT_PROCESS` only; status 0 ends QEMU with code 33, nonzero with code 35. |
| `NtWriteFile` | Partial | Console handles `0x101` (stdout) and `0x102` (stderr) only; writes bytes to COM1, max 16 MiB, fills `IO_STATUS_BLOCK`. Other handles return `STATUS_INVALID_HANDLE`. |
| `NtReadFile` | Partial | Reads opened initramfs file handles into the user buffer and fills `IO_STATUS_BLOCK`. `HANDLE_STDIN` reads from COM2 (test input via QEMU TCP socket) and blocks until bytes arrive. |
| `NtClose` | Partial | Closes kernel-created table handles (`0x200`+); the three standard handles are accepted and stay valid. |
| `NtAllocateVirtualMemory` | Working | `MEM_RESERVE | MEM_COMMIT` only; page protections listed in [architecture-overview.md](architecture-overview.md); up to 256 MiB per call; explicit or zero base. |
| `NtFreeVirtualMemory` | Partial | `MEM_RELEASE` with size 0 for allocations made by `NtAllocateVirtualMemory`; `MEM_DECOMMIT` returns `STATUS_NOT_SUPPORTED`. |
| `NtDelayExecution` | Working (no APC) | Waits on PIT ticks with interrupts enabled; `Alertable` ignored because no APC delivery exists. |
| `NtQueryPerformanceCounter` | Working | Virtual 10 MHz frequency derived from 100 Hz PIT; 10 ms counter steps. Counter and frequency pointers may each be null. |
| `NtCreateThread` | Working | Shakilla-specific simplified thread creation; maps stack + TEB and queues the thread. Only `CREATE_SUSPENDED` is accepted as an extra flag. |
| `NtExitThread` | Working | Ends the calling thread, wakes waiters and schedules another thread. |
| `NtWaitForSingleObject` | Partial | Thread handles only; timed waits use PIT ticks. Other handle types return `STATUS_INVALID_HANDLE`. |
| `NtCreateFile` | Partial | Read-only initramfs files under `C:\Shakilla\`; `GENERIC_READ`, `FILE_SHARE_READ`, `OPEN_EXISTING`. No write, create, directories or security. |
| `NtQueryInformationFile` | Partial | `FileStandardInformation` and `FilePositionInformation` for initramfs files. |
| `NtYieldExecution` | Working | Yields to another Ready thread; no-op when it is the only runnable thread. |
| `NtTls` | Working | Custom per-thread TLS slots used by `kernel32!Tls*`; not a Windows NT API number. |
| `NtCreateEvent` | Working | Process-local event object; `ManualReset` and `InitialState` are 0/1. |
| `NtSetEvent` | Working | Signals the event and wakes waiters; auto-reset events are consumed. |
| `NtResetEvent` | Working | Clears the event. |
| `NtResumeThread` | Working | Moves a `CREATE_SUSPENDED` thread from `Suspended` to `Ready`; returns the previous suspend count (0 or 1). Exercised by `RESUME_THREAD_OK`. |
| `NtWaitForMultipleObjects` | Implemented (untested) | Waits on up to 64 thread/event handles; `WaitAll` waits for all, otherwise any one. Timeouts use PIT ticks. Not verified end-to-end: the sample's `WAIT_MULTI_OK` marker does not appear in the serial log of either firmware. |
| `NtCreateProcess` | Implemented (untested) | Shakilla-specific process creation; loads a PE from initramfs into a new address space and creates its main thread. MVP: hardcodes `Apps/child.exe`. The current test sample never spawns a child process. |
| `NtAddVectoredExceptionHandler` | Implemented (untested) | Registers a vectored exception handler; invoked on user-mode exceptions. Not exercised by the automated test suite. |
| `NtRemoveVectoredExceptionHandler` | Implemented (untested) | Removes a previously registered vectored exception handler. Not exercised by the automated test suite. |
| `NtExceptionComplete` | Implemented (untested) | Called by VEH trampoline after handler returns; `EXCEPTION_CONTINUE_EXECUTION` resumes, `EXCEPTION_CONTINUE_SEARCH` tries next handler. Not exercised by the automated test suite. |
| `NtQueryDirectoryFile` | Implemented (untested) | Enumerates the files of the per-process writable in-memory filesystem; `FileNamesInformation` (class 9) only. No Win32 wrapper. |
| `NtCreateKey` | Implemented (untested) | Creates or opens a key in the per-process in-memory registry. No Win32 wrapper. |
| `NtSetValueKey` | Implemented (untested) | Writes a UTF-16 value into an in-memory registry key. No Win32 wrapper. |
| `NtQueryValueKey` | Implemented (untested) | Reads a value back from an in-memory registry key. No Win32 wrapper. |
| `RtlExitUserProcess` | Working | Calls `NtTerminateProcess(CURRENT_PROCESS, status)` and spins if it ever returns. |
| `RtlUserThreadStart` | Working | Thread exit trampoline: forwards the thread function's `EAX` result to `NtExitThread`. |
| `RtlUserThreadStartThunk` | Working | Thread entry trampoline: moves the parameter from `R10` into `RCX` and jumps to the start address in `R8`. |

SSN `0x18` (`NtTerminateProcessEx`) is dispatched by the kernel but has no
`ntdll.dll` syscall stub, so user mode cannot reach it. The registry and
directory syscalls above have no `kernel32.dll` wrapper and are not exercised
by the automated test suite.

## `kernel32.dll` exports

| API | Status | Notes |
| --- | --- | --- |
| `ExitProcess` | Working | Calls `NtTerminateProcess(CURRENT_PROCESS, code)`; code 0 prints `USER_EXIT_OK` and exits QEMU with 33. |
| `TerminateProcess` | Partial | Only `CURRENT_PROCESS` (`-1`) is accepted; other handles set last error 5 and return `FALSE`. |
| `GetCommandLineW` | Working | Assembly helper: reads TEB → PEB → `ProcessParameters` → `CommandLine.Buffer`; returns UTF-16 `"hello.exe"`. |
| `GetCurrentProcess` | Working | Returns pseudo handle `-1`. |
| `GetCurrentThread` | Working | Returns pseudo handle `-2`. |
| `GetCurrentProcessId` | Working | Reads low 32 bits of TEB `ClientId.UniqueProcess` (`1`). |
| `GetCurrentThreadId` | Working | Reads low 32 bits of TEB `ClientId.UniqueThread` (`1`). |
| `GetLastError` | Working | Reads TEB `LastErrorValue` at `gs:[0x68]`. |
| `SetLastError` | Working | Writes TEB `LastErrorValue` at `gs:[0x68]`. |
| `GetStdHandle` | Working | Maps `STD_INPUT_HANDLE` (-10), `STD_OUTPUT_HANDLE` (-11), `STD_ERROR_HANDLE` (-12) to `0x100`, `0x101`, `0x102`; other values return `INVALID_HANDLE_VALUE` with error 6. |
| `QueryPerformanceCounter` | Working | Wraps `NtQueryPerformanceCounter`; returns `TRUE`/`FALSE` and sets last error. |
| `Sleep` | Working | Blocks the calling thread through `NtDelayExecution`; another Ready thread runs while it waits. |
| `VirtualAlloc` | Working | Wraps `NtAllocateVirtualMemory` with `ZeroBits = 0`. Only `MEM_RESERVE | MEM_COMMIT`; `MEM_COMMIT` alone or other allocation types fail with error 50. |
| `VirtualFree` | Partial | Wraps `NtFreeVirtualMemory`; only `MEM_RELEASE` with size 0 succeeds (error 50 for `MEM_DECOMMIT`). |
| `WriteFile` | Partial | Works for console handles obtained from `GetStdHandle`; writes to COM1, stores bytes written, sets last error. No files, pipes or other handles. |
| `WriteConsoleA` | Partial | Forwards to `WriteFile` for console handles; ANSI only, ignores console modes. |
| `CreateThread` | Working | Wraps `NtCreateThread`; only flags `0` or `CREATE_SUSPENDED` are accepted. Suspended threads can be resumed with `ResumeThread`. |
| `CreateProcessA` | Implemented (untested) | MVP: wraps `NtCreateProcess`; always loads `Apps/child.exe`. The current test sample declares but never calls it; no child process is spawned in the test. |
| `ExitThread` | Working | Wraps `NtExitThread`; never returns. |
| `WaitForSingleObject` | Partial | Thread handles and `INFINITE`/finite timeouts; returns `WAIT_OBJECT_0`, `WAIT_TIMEOUT` or `WAIT_FAILED`. |
| `SwitchToThread` | Working | Wraps `NtYieldExecution`. |
| `CreateFileA` | Partial | Read-only initramfs files; ANSI paths under `C:\Shakilla\`. No `CreateFileW`, security attributes, templates or write access. |
| `ReadFile` | Partial | Works for opened initramfs file handles and stdin (COM2). |
| `CloseHandle` | Working | Wraps `NtClose`. |
| `GetFileSizeEx` | Working | Wraps `NtQueryInformationFile` class 5 and returns `EndOfFile`. |
| `TlsAlloc` | Working | Allocates a process-wide TLS slot index through `NtTls`. |
| `TlsFree` | Working | Clears the slot in every thread. |
| `TlsSetValue` | Working | Stores a value in the calling thread's slot. |
| `TlsGetValue` | Working | Reads the calling thread's slot; unset slots return `NULL`. |
| `CreateEventA` | Working | Wraps `NtCreateEvent`; name parameter ignored. |
| `CreateEventW` | Working | Wraps `NtCreateEvent`; name parameter ignored. |
| `SetEvent` | Working | Wraps `NtSetEvent`. |
| `ResetEvent` | Working | Wraps `NtResetEvent`. |
| `ResumeThread` | Working | Wraps `NtResumeThread`; returns previous suspend count (0 or 1) or `0xFFFFFFFF` on error. |
| `WaitForMultipleObjects` | Implemented (untested) | Wraps `NtWaitForMultipleObjects`; returns `WAIT_OBJECT_0 + index`, `WAIT_TIMEOUT` or `WAIT_FAILED`. The test sample does not receive `WAIT_OBJECT_0` (`WAIT_MULTI_OK` does not appear in the serial log). |

Unresolved NTSTATUS values are translated to Win32 error codes in
`crates/wincompat/kernel32/src/lib.rs`; unknown statuses map to `317`
(`ERROR_MR_MID_NOT_FOUND`).

## Not implemented

None of the following exist yet; importing them will cause PE loading to fail
with an unresolved import error:

- `kernelbase.dll`, `advapi32.dll`, `user32.dll`, `gdi32.dll`, `shell32.dll`,
  `msvcrt.dll`, UCRT or any other Windows DLL.
- Fibers, process/thread synchronization objects beyond thread-handle waits and
  events, timers, APCs.
- Persistent (on-disk) writable files, real directories, pipes, memory-mapped
  files and a persistent Windows registry. The kernel does contain a
  per-process writable in-memory filesystem (`NtCreateFile` with
  `CREATE_ALWAYS`/`OPEN_ALWAYS`/`GENERIC_WRITE`, plus `NtQueryDirectoryFile`)
  and a per-process in-memory registry (`NtCreateKey`/`NtSetValueKey`/
  `NtQueryValueKey`); neither is exercised by the automated test suite,
  neither has a Win32 wrapper, and neither survives process exit.
- Verified TLS-callback execution: the kernel parses TLS directories and chains
  callbacks (`loader/tls.rs`), but no current test image carries a TLS
  directory, so the path is unverified. Frame-based exception handling (SEH)
  and stack unwinding are absent; only vectored handlers exist. DLL load
  notifications, resources, manifests, COM and .NET are absent.
- Windows syscall table compatibility: Shakilla uses its own SSNs (`0x00..0x1C`).
  Unmodified Windows `ntdll.dll` binaries are not a target yet; the provided
  `ntdll.dll` is Shakilla's own build.
- GUI, networking, audio, drivers, power management, SMP.
- Unmodified WinRust shell binaries (`topbar`, `reshell`, `rust-explorer`,
  `rust-search`, `rtaskmgr-win32`, etc.). WinRust is a set of native Win32
  Windows shell replacements, not an operating system; running those binaries
  would require the GUI, shell, NTFS and process-investigation surfaces that
  Shakilla does not implement yet. Porting individual WinRust modules directly
  to Shakilla's framebuffer/syscalls is a possible later direction.

## PE loader support

| Feature | Status |
| --- | --- |
| PE32+ (`0x20B`) x86_64 (`0x8664`) images | Supported |
| PE32 / ARM64 / other machines | Rejected |
| Section alignment `0x1000`, file alignment 1..`0x10000` | Required |
| Headers and section raw data mapping | Supported |
| BSS tails and zero-filled pages | Supported (zeroed frames) |
| Base relocations `ABSOLUTE`, `HIGHLOW`, `DIR64` | Supported; other types fail |
| Preferred base honored when free | Yes; fallback window `1..12 GiB` uses relocations |
| Import resolution by name and ordinal | Supported against already loaded modules |
| DLL lookup order | Previously loaded modules only, case-insensitive base name |
| Forwarded exports | Rejected (`exports: forwarded exports are not supported`) |
| Delay-load imports, bound imports, load config | Ignored / unsupported |
| TLS directory / callbacks | Parsed and invoked (`loader/tls.rs`); unverified — no test image carries a TLS directory |
| Section protections | Executable from `0x2000_0000`, writable from `0x8000_0000`, NX otherwise; RWX sections allowed |

## Environment and process contract

- One process (`PID 1`) with a main thread (`TID 1`) and user-created threads
  (`TID 2` and above). Threads share the process address space.
- Main user stack: 1 MiB at `0x5000_0000`; entry RSP `STACK_TOP - 8` (16-byte
  aligned top minus 8 to match Windows x64 function entry alignment). Created
  thread stacks are allocated downward from `0x4000_0000` and their TEBs from
  `0x6100_0000`.
- Command line `"hello.exe"`; image path `C:\Shakilla\Apps\hello.exe`.
- Standard handles: stdin `0x100`, stdout `0x101`, stderr `0x102`. Kernel
  objects use handle values `0x200` and above.
- `hello.exe` sample (built by xtask from `userland/samples/hello.c`) exercises
  `HELLO_PE_OK`, `CMDLINE_OK`, `VALLOC_OK`, `VFREE_OK`, `QPC_OK`, `IDS_OK`,
  `THREAD_OK`, `THREAD_WAIT_OK`, `FS_OPEN_OK`, `FS_READ_OK`, `EVENT_OK`,
  `TLS_OK`, `RESUME_THREAD_OK`, `STDIN_OK` and `USER_EXIT_OK`, plus kernel
  `KERNEL_OK`, the UVC boot-selftest markers and QEMU exit code 33.
  `Apps/child.exe` ships in the initramfs, but the current sample never spawns
  it. The sample's dormant TLS callback (`TLS_CALLBACK_OK`) does not run
  because the MinGW build produces no PE TLS directory.

## Verification

`cargo run -p xtask -- test` requires every marker in `REQUIRED_MARKERS`
(`xtask/src/qemu/mod.rs`): `KERNEL_OK`, `HELLO_PE_OK`, `CMDLINE_OK`,
`VALLOC_OK`, `VFREE_OK`, `QPC_OK`, `IDS_OK`, `THREAD_OK`, `THREAD_WAIT_OK`,
`FS_READ_OK`, `EVENT_OK`, `RESUME_THREAD_OK`, `TLS_OK`, `USER_EXIT_OK`,
`UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK` and `UVC_MJPEG_OK`;
it rejects failure/exception markers (including `STDIN_FAIL`) and requires
QEMU exit code 33. The stdin scenario additionally prints `STDIN_READY` before
the injected byte and `STDIN_OK` after it. The same contract passes with
`--firmware uefi`; both firmwares were verified locally at commit `89512f2`
(WSL execution path). For a pushed commit, take the latest CI run as
authoritative. This is the only claim of working behavior; anything not
covered by the code paths above is unimplemented or unverified.
