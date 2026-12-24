# Subsystem Notes

Deep technical notes for maintainers. Each file describes one subsystem, the
modules that implement it, invariants to preserve when changing it and known
limitations. Public high-level documentation lives in
[docs/public/architecture-overview.md](../../public/architecture-overview.md).

| Note | Covers |
| --- | --- |
| [kernel.md](kernel.md) | Boot flow, trap/exception model, syscall ABI and dispatch, module map |
| [memory.md](memory.md) | Physical frame bitmap, kernel heap, 4-level paging, address spaces |
| [cpu.md](cpu.md) | CPU capability probing, FPU context policy, fast memory routines, benchmark harness |
| [performance.md](performance.md) | Performance measurement contract (schema v1), monotonic clock/fallback and precision limits |
| [scheduler.md](scheduler.md) | Threads, stacks/TEBs, context switches, blocking and waits |
| [drivers.md](drivers.md) | COM1 serial, PIT/PIC, PS/2 keyboard, IRQ handling |
| [filesystem.md](filesystem.md) | Initramfs (`SHAKFS01`), read-only NT file syscalls, planned write support |
