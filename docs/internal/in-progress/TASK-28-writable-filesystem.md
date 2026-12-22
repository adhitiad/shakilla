# TASK-28 — Writable Filesystem Layer

- Priority: P1
- Status: Not started
- Audit: —
- Depends on: TASK-07 (filesystem core), TASK-11 (memory management), TASK-12 (process isolation), TASK-15 (device framework)

## Objective

Define and implement Shakilla's writable filesystem layer — a POSIX-like persistent filesystem that supports read, write, create, delete, and rename operations on files and directories. The filesystem must integrate with the PE subsystem and Windows compatibility layer, never claiming NTFS parity without executable evidence.

## Scope

- A writable virtual disk partition mounted at root (/) or specific path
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
- [ ] Build the filesystem module and verify it loads in QEMU
- [ ] Test file operations with sample PE executables
- [ ] Verify persistent storage across reboots
- [ ] Run filesystem tests and verify output markers (FS_WRITE_OK, FS_DELETE_OK, FS_PERSIST_OK)
- [ ] Update API reference with filesystem API documentation
- [ ] Update architecture overview with filesystem layer diagram

## Acceptance criteria

The writable filesystem loads in QEMU, supports basic file operations with PE executables, persists data across reboots, and tests show all markers. No claim of "writable filesystem" is made until working executables demonstrate the features.

## Out of scope

NTFS features (journals, compression, encryption, ACLs, symbolic links), network filesystems (NFS/SMB), multiple filesystem types, advanced file permissions, volume management, and general "file system" claims without working executables.