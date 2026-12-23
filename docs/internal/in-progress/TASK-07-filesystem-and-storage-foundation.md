# TASK-07 — Filesystem and Storage Foundation

- Priority: P2
- Status: Done — PR #10 merged
- Audit: A-07
- Depends on: TASK-05

## Objective

Define a safe filesystem abstraction and persistent writable storage path without confusing initramfs reads with general Windows filesystem support.

## Scope

- Separate immutable initramfs from writable/persistent storage.
- Define VFS node, file handle, directory, path, seek, and error contracts.
- Define path normalization, case behavior, drive mapping, and traversal protection.
- Decide on an initial writable filesystem or block-backed format based on complexity and testability.
- Keep registry, pipes, memory mapping, and full NTFS support explicitly out of scope unless separately designed.

## Checklist

- [ ] Write storage/VFS design decision with trade-offs.
- [ ] Define path normalization and access policy.
- [ ] Add tests for traversal, separators, case, invalid UTF-16/ANSI paths, and long paths.
- [ ] Define file position and concurrent access semantics.
- [ ] Implement a minimal writable backend only after the design is accepted.
- [ ] Add create/read/write/seek/close and persistence reboot tests.
- [ ] Verify disk-full and I/O-error behavior.
- [ ] Update API matrix to distinguish initramfs and writable storage.
- [ ] Run lint and BIOS/UEFI tests.

## Acceptance criteria

The filesystem contract is explicit, path traversal is blocked, and any claimed write support persists across reboot tests.

## Out of scope

Claiming NTFS compatibility or implementing the Windows registry in this task.
