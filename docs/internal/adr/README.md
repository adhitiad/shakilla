# Architecture Decision Records

Each ADR records one significant design decision: context, decision, status
and consequences. Keep them short and immutable once accepted; supersede with
a new ADR instead of editing history.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-bootloader.md) | Use the `bootloader` crate for BIOS/UEFI images | Accepted |
| [0002](0002-memory.md) | Bitmap frame allocator + `linked_list_allocator` heap | Accepted |
| [0003](0003-syscall-abi.md) | Custom NT-style syscall numbers with Windows x64 ABI | Accepted |
