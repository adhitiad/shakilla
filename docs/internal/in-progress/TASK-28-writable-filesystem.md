# TASK-28 — Writable Filesystem Layer

- Priority: P1
- Status: Not started
- Audit: —
- Depends on: TASK-07 (filesystem core), TASK-11 (memory management), TASK-12 (process isolation), TASK-15 (device framework)

## Objective

Define and implement Shakilla's writable filesystem layer — a POSIX-like persistent filesystem that supports read, write, create, delete, and rename operations on files and directories. The filesystem must integrate with the PE subsystem and Windows compatibility layer, never claiming NTFS parity without executable evidence.

## Scope

- A writable virtual disk partition mounted at root (/) or specific path
- Partition policy (mandatory):
  - If only one storage device is present (NVMe or SATA/virtio-blk), the device must have exactly one partition that spans the usable area; no additional partitions may be created at build or install time.
  - If two storage devices are present (default: one NVMe and one SATA/AHCI), each device keeps its own single partition and they are never merged or spanned; the bootloader menu (UEFI/BIOS) presents all detected storage devices so the user can choose the boot device, and the non-selected device remains available for user data with its own one-partition layout.
  - The build/test harness (`xtask`) and any future installer must refuse to create a second partition on a single-device system rather than silently adding one.
- Basic filesystem operations: CreateFile, WriteFile, ReadFile, DeleteFile, MoveFile, FindFirstFile, FindNextFile
- Directory operations: CreateDirectory, RemoveDirectory, GetCurrentDirectory, SetCurrentDirectory
- File attributes: Read/Write/Del permissions (simple model initially)
- File metadata: size, timestamps (access, modify, create)
- Support for long filenames (255 UTF-16 characters like Windows)
- Basic file locking with share modes and exclusive locks
- Integration with Windows-compatible APIs: NtCreateFile, NtWriteFile, NtReadFile, NtDeleteFile
- Virtual disk image file that can be loaded/saved
- No journaling initially, no compression, no encryption
- No symbolic links/hard links initially, no ACLs beyond simple read/write

## Checklist

- [ ] Design the filesystem data structures (inode/superblock equivalent)
- [ ] Implement basic file operations: create, read, write, close
- [ ] Implement directory operations: create, remove, traverse
- [ ] Implement file metadata (size, timestamps)
- [ ] Implement basic file locking model
- [ ] Create a writable virtual disk image format
- [ ] Enforce the partition policy: exactly one partition on single-device systems; one partition per device with separate NVMe/SATA layouts on dual-device systems
- [ ] Build a test harness that creates two virtual disks (one NVMe, one SATA/AHCI) and verifies each gets its own single partition; verify bootloader menu enumerates both devices for dual-device builds
- [ ] Build the filesystem module and verify it loads in QEMU
- [ ] Test file operations with sample PE executables
- [ ] Verify persistent storage across reboots when only one device is used
- [ ] Run filesystem tests and verify output markers (FS_WRITE_OK, FS_DELETE_OK, FS_PERSIST_OK)

## Acceptance criteria

The writable filesystem loads in QEMU, supports basic file operations with PE executables, persists data across reboots, and tests show all markers. No claim of "writable filesystem" is made until working executables demonstrate the features.

Partition enforcement (mandatory, tested):
- Single-device builds produce exactly one partition spanning the usable disk area; build/install must refuse, not silently add, a second partition.
- Dual-device builds keep one partition per device (NVMe and SATA/AHCI separate, never spanned); bootloader menu enumerates both devices and lets the user select the boot target; the non-selected device remains writable for user data with its own one-partition layout.

## Out of scope

NTFS features (journals, compression, encryption, ACLs, symbolic links), network filesystems (NFS/SMB), multiple filesystem types, advanced file permissions, volume management, and general "file system" claims without working executables.