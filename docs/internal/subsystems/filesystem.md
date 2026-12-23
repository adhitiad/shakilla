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
| `Apps/child.exe` | Child-process sample (spawned by `conform:spawn_*`, prints `CHILD_OK`) |
| `Apps/tls_fixture.exe` | Hand-built TLS-callback fixture (prints `TLS_CALLBACK_OK`) |
| `Data/sample.txt` | Test data file (`SHAKILLA_FS_OK\r\n`, 16 bytes) |

- The kernel parses the archive at boot and exposes read-only file objects.
- Windows paths under `C:\Shakilla\` map case-insensitively to initramfs
  names, e.g. `C:\Shakilla\Data\sample.txt`.

## Persistent block-backed volume (`fs/volume.rs`, `drivers/block.rs`, `fs/fat/`)

TASK-07 adds a block-device abstraction and a persistent FAT12/16 volume
with VFAT Long File Name (LFN) support.

- `drivers/block.rs`: `BlockDevice` trait (512-byte sector read/write) plus a
  provisional **ATA PIO** adapter (polled, LBA28, primary channel master,
  drive master). `flush_cache()` is called after every sector write so data
  reaches the disk image before QEMU exits.
- `fs/fat/`: allocation-free FAT12/FAT16 parser with VFAT LFN support.
  Split into small modules (`bpb`, `table`, `dir`, `file`, `lfn`, `mod`)
  each under the 500-line limit. Supports root directory read, subdirectory
  traversal, file read, file create (new cluster chain + directory entry),
  and file size update on close. Delete/rename/multi-level subdirectories
  are deferred to TASK-28.
- `fs/volume.rs`: `Volume` wrapper over `BlockDevice`. open/create/read/write
  plus directory-entry size update on disk. Owned by the boot process (PID 1);
  child processes see `None`. If no disk is present at boot, the kernel
  continues without persistent storage rather than panicking — the writable
  in-memory filesystem remains available.
- Volume write errors propagate as NTSTATUS: `BlockError::NotReady` →
  `STATUS_DISK_FULL`; `DeviceError`/`Timeout`/`OutOfRange`/`DataError` →
  `STATUS_IO_ERROR`.

### xtask disk image

`target/disk.img` is a persistent FAT12 floppy image (2880 sectors, 1.44 MiB).
When it exists, the QEMU runner attaches it as a second raw drive
(`-drive format=raw,file=disk.img,cache=writethrough`) so persistence tests can
write to the block-backed volume, re-open it and verify the read-back.

The image is not created by the build. On a fresh checkout the run continues
without persistent storage (the kernel logs `no disk available` and keeps the
writable in-memory filesystem), which is what CI does. Both the native and the
WSL QEMU paths skip the drive when the file is missing; `xtask/src/qemu/` owns
this behaviour.

## Writable in-memory filesystem (`fs/writable.rs`)

- Each process owns a `WritableFs`: files stored as `Vec<u8>` on the kernel
  heap, keyed by normalized uppercase path. Limits: 64 MiB per file, 4096
  files.
- `NtCreateFile` with `CREATE_NEW`/`CREATE_ALWAYS`/`OPEN_ALWAYS`/
  `TRUNCATE_EXISTING` plus `GENERIC_WRITE` creates or opens writable files:
  volume first (when available), falling back to `WritableFs`. Create
  dispositions consult the initramfs namespace first and never shadow it.
- `OPEN_EXISTING` searches initramfs first, then the volume, then
  `WritableFs`. Writable files are never resolved by `OPEN_EXISTING` —
  reopen them with `OPEN_ALWAYS`.
- The UVC frame consumer writes decoded BMP/RAW frames into this filesystem
  (`C:\Shakilla\UVC\frame_NNNN.bmp`); see [drivers.md](drivers.md).
- Nothing is persistent: contents live only until the process exits and the
  machine reboot loses everything.

## Syscalls

| SSN | Name | Behaviour |
| --- | --- | --- |
| `0x0B` | `NtCreateFile` | Read-only initramfs files (`OPEN_EXISTING`, `GENERIC_READ`) and writable files (create dispositions + `GENERIC_WRITE`). Create dispositions consult the initramfs namespace first and never shadow it (`CREATE_NEW` → `STATUS_OBJECT_NAME_COLLISION`; other dispositions on an initramfs name → `STATUS_ACCESS_DENIED`). Writable handles honor exactly the requested access. Returns a handle at `0x200+`. |
| `0x02` | `NtReadFile` | Reads from an opened initramfs, volume or writable in-memory file handle into the user buffer, fills `IO_STATUS_BLOCK`. `HANDLE_STDIN` blocks on COM2 until bytes arrive; verified end-to-end (`STDIN_OK`, both firmwares). See [drivers.md](drivers.md). |
| `0x0C` | `NtQueryInformationFile` | Supports `FileStandardInformation` (class 5) and `FilePositionInformation` (class 4) for initramfs, volume and writable files; other classes return `STATUS_INVALID_INFO_CLASS`. |
| `0x19` | `NtQueryDirectoryFile` | Enumerates the writable in-memory filesystem's files as `FILE_NAMES_INFORMATION` (class 9); writable file handles only. Not exercised by the automated test suite. |
| `0x1D` | `NtSetInformationFile` | Supports `FilePositionInformation` (class 4): 8-byte absolute byte offset (seek). Works for initramfs, volume and writable files. Other classes return `STATUS_INVALID_INFO_CLASS`; short buffers return `STATUS_BUFFER_TOO_SMALL`. Not exercised directly by the suite; exercised through `kernel32!SetFilePointer` and persistence checks (`FS_PERSIST_OK`). |
| `0x03` | `NtClose` | Closes table handles `0x200+`; standard handles `0x100..0x102` remain valid. |

## Win32 wrappers (`crates/wincompat/kernel32`)

`CreateFileA`, `ReadFile`, `WriteFile`, `CloseHandle`, `GetFileSizeEx` and
`SetFilePointer` forward to the `ntdll.dll` stubs; file handles use the same
`Handle::File` table entries. Since TASK-03 the writable-file create
dispositions are reachable through `CreateFileA` (`GENERIC_WRITE` +
`CREATE_NEW` / `CREATE_ALWAYS` / `OPEN_ALWAYS` / `TRUNCATE_EXISTING`) and the
whole initramfs + volume + writable-file surface is covered by the conformance
suite (`conform:createfile_*`, `conform:writable_*`, `conform:readfile_*`,
`conform:getfilesizeex_*`, `conform:persist_*`, `conform:diskfull_*`,
`conform:ioerror_*`). `OPEN_EXISTING` searches initramfs → volume → writable;
writable files are never resolved by `OPEN_EXISTING` — reopen them with
`OPEN_ALWAYS`. TASK-03 fixed the double path normalization; TASK-07 added the
volume as an intermediate layer. The writable path is hardened: create
dispositions consult the initramfs namespace first and never shadow a
read-only name, and writable handles enforce exactly the requested access
(`readable`/`writable` reflect `GENERIC_READ`/`GENERIC_WRITE`; reading a
write-only handle returns `STATUS_ACCESS_DENIED`). There is no Win32 wrapper
for `NtQueryDirectoryFile` or the registry syscalls yet (compatibility matrix
K5).

## Invariants and limits

- The initramfs is strictly read-only; writable storage is per-process
  in-memory plus an optional block-backed volume owned by the boot process.
  `NtWriteFile` writes to the serial console (standard handles) and to
  writable files (volume or in-memory); nothing else is written to disk.
- No real disk driver beyond the provisional ATA PIO adapter; no FAT/NTFS
  support beyond the FAT12/16 + LFN parser; no page cache; no symbolic/hard
  links; no ACLs; no journaling.
- `NtCreateFile` create dispositions never shadow an initramfs file:
  `CREATE_NEW` → `STATUS_OBJECT_NAME_COLLISION`; other dispositions on an
  initramfs name → `STATUS_ACCESS_DENIED`.
- Writable handles honor exactly the requested access (`readable`/`writable`
  reflect `GENERIC_READ`/`GENERIC_WRITE`; reading a write-only handle returns
  `STATUS_ACCESS_DENIED`).
- Volume size limits: 64 MiB per file, 4096 files (shared with in-memory
  writable FS caps).
- Planned: directory create/remove/rename (TASK-28); virtio-blk/AHCI/NVMe
  block device drivers (TASK-15); block request queueing/cache (TASK-18).