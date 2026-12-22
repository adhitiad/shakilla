# Filesystem Subsystem

## Initramfs (`SHAKFS01`)

- `xtask` builds `target/initramfs.img` before the kernel; `kernel/build.rs`
  embeds it in the kernel image.
- Format magic `SHAKFS01` followed by a directory of entries. Current entries:

| Archive path | Purpose |
| --- | --- |
| `System32/ntdll.dll` | Native syscall layer DLL |
| `System32/kernel32.dll` | Win32 DLL |
| `Apps/hello.exe` | Test sample executable |
| `Apps/child.exe` | Child-process sample (ships in the image; spawned by the `conform:spawn_*` K3 checks, prints `CHILD_OK`) |
| `Apps/tls_fixture.exe` | Hand-built TLS-callback fixture (generated per build by `xtask/src/tls_fixture/`, self-validated with `shakilla-pe`; spawned by `conform:tls_fixture_*`, prints `TLS_CALLBACK_OK`) |
| `Data/sample.txt` | Test data file (`SHAKILLA_FS_OK\r\n`, 16 bytes) |

- The kernel parses the archive at boot and exposes read-only file objects.
- Windows paths under `C:\Shakilla\` map case-insensitively to initramfs
  names, e.g. `C:\Shakilla\Data\sample.txt`.

## Writable in-memory filesystem (`fs/writable.rs`)

- Each process owns a `WritableFs`: files stored as `Vec<u8>` on the kernel
  heap, keyed by normalized uppercase path. Limits: 64 MiB per file, 4096
  files.
- `NtCreateFile` with `CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/
  `TRUNCATE_EXISTING` plus `GENERIC_WRITE` creates or opens writable files
  here; `OPEN_EXISTING` still resolves against the read-only initramfs.
- The UVC frame consumer writes decoded BMP/RAW frames into this filesystem
  (`C:\Shakilla\UVC\frame_NNNN.bmp`); see [drivers.md](drivers.md).
- Nothing is persistent: contents live only until the process exits and the
  machine reboot loses everything. There is no disk driver or block device.

## Syscalls

| SSN | Name | Behaviour |
| --- | --- | --- |
| `0x0B` | `NtCreateFile` | Read-only initramfs files (`OPEN_EXISTING`, `GENERIC_READ`) and writable in-memory files (create dispositions + `GENERIC_WRITE`). Create dispositions consult the initramfs namespace first and never shadow it (`CREATE_NEW` → `STATUS_OBJECT_NAME_COLLISION`; other dispositions on an initramfs name → `STATUS_ACCESS_DENIED`). Writable handles honor exactly the requested access (`readable`/`writable` reflect `GENERIC_READ`/`GENERIC_WRITE`). Returns a handle at `0x200+`. |
| `0x02` | `NtReadFile` | Reads from an opened initramfs file handle into the user buffer, fills `IO_STATUS_BLOCK`. `HANDLE_STDIN` blocks on COM2 until bytes arrive; the automated QEMU test feeds them through the COM2 chardev socket and is verified end-to-end (`STDIN_OK`, both firmwares). See [drivers.md](drivers.md). |
| `0x0C` | `NtQueryInformationFile` | Supports `FileStandardInformation` (class 5) and `FilePositionInformation` (class 4) for initramfs and writable files; other classes return `STATUS_INVALID_INFO_CLASS`. |
| `0x19` | `NtQueryDirectoryFile` | Enumerates the writable in-memory filesystem's files as `FILE_NAMES_INFORMATION` (class 9); writable file handles only. Not exercised by the automated test suite. |
| `0x03` | `NtClose` | Closes table handles `0x200+`; standard handles `0x100..0x102` remain valid. |

## Win32 wrappers (`crates/wincompat/kernel32`)

`CreateFileA`, `ReadFile`, `WriteFile`, `CloseHandle` and `GetFileSizeEx`
forward to the `ntdll.dll` stubs; file handles use the same `Handle::File`
table entries. Since TASK-03 the writable-file create dispositions are
reachable through `CreateFileA` (`GENERIC_WRITE` + `CREATE_NEW` /
`CREATE_ALWAYS` / `OPEN_ALWAYS` / `TRUNCATE_EXISTING`) and the whole
initramfs + writable-file surface is covered by the conformance suite
(`conform:createfile_*`, `conform:writable_*`, `conform:readfile_*`,
`conform:getfilesizeex_*`). `OPEN_EXISTING` still resolves only against the
initramfs; reopen writable files with `OPEN_ALWAYS`. TASK-03 also fixed the
double path normalization that made every writable create disposition fail
with `STATUS_OBJECT_NAME_NOT_FOUND`, and the `NtQueryDirectoryFile` name
truncation. The PR review iteration hardened the writable path further:
create dispositions consult the initramfs namespace first and never shadow a
read-only name, and writable handles enforce exactly the requested access
(`readable`/`writable` reflect `GENERIC_READ`/`GENERIC_WRITE`; reading a
write-only handle returns `STATUS_ACCESS_DENIED`). There is no Win32 wrapper
for `NtQueryDirectoryFile` or the registry syscalls yet (compatibility matrix
K5).

## Invariants and limits

- The initramfs is strictly read-only; writable storage is per-process and
  in-memory only. `NtWriteFile` writes to the serial console (standard
  handles) and to writable in-memory files; nothing is written to disk
  (there is no disk), files cannot be deleted and there is no explicit seek
  API. Reads advance the handle's sequential offset, which
  `FilePositionInformation` reports.
- No real disk driver, VFS layer, FAT/NTFS support or page cache.
- Planned: persistent writable storage behind a block device (TASK-07);
  Win32 wrappers for directory enumeration and the registry (follow-up, K5).