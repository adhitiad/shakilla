# AGENTS.md — Shakilla OS

Shakilla is a from-scratch x86_64 operating system written in Rust. It has its own
kernel and a Windows-compatible user-mode personality (PE loader, NT-style syscalls,
`ntdll.dll`, `kernel32.dll`, ...).

Every agent working in this repository must read and follow the project rules before
editing code:

- Rule index: [`.agents/rules/README.md`](.agents/rules/README.md)
- Skill index: [`.agents/skills/README.md`](.agents/skills/README.md)
- Architecture: [`docs/public/architecture-overview.md`](docs/public/architecture-overview.md)
- Windows compatibility matrix: [`docs/public/api-reference.md`](docs/public/api-reference.md)
- Internal roadmap: [`docs/internal/roadmap.md`](docs/internal/roadmap.md)
- Internal docs index: [`docs/internal/README.md`](docs/internal/README.md)
- Task backlog: [`docs/internal/in-progress/README.md`](docs/internal/in-progress/README.md)
- Application compatibility register: [`docs/internal/application-compatibility-workloads.md`](docs/internal/application-compatibility-workloads.md)

## Hard rules (short version)

1. **500-line limit.** No hand-written source file may exceed 500 lines. Split into
   modules with one clear responsibility before that happens.
2. **English code.** Identifiers, comments, doc comments, commit messages and docs
   are written in English. Conversation with the user is in Indonesian.
3. **Simple, working, capable.** Prefer plain, boring, readable code. Simplicity must
   never remove correctness, ABI fidelity or real functionality.
4. **Real Windows compatibility.** `ntdll.dll` is the syscall layer; higher DLLs call
   `ntdll` like on Windows. Never fake compatibility or claim something runs when it
   has not been booted and verified in QEMU.
5. **Zero warnings, zero errors.** `cargo check -p shakilla-kernel --target x86_64-unknown-none`
   must pass with **0 warnings** and **0 errors**. `cargo run -p xtask -- test` must pass
   for kernel or userland changes; show the real serial output and the QEMU exit status.
   Warning and error counts must be zero before claiming completion; never sacrifice
   performance or security to remove a warning. Fix warnings properly (delete unused code,
   add an underscore prefix to intentionally unused variables, or use an item-level
   `#[allow(dead_code)]` only for code that is genuinely unused but scheduled for a future
   task). Do not use module-wide blanket attributes such as `#![allow(unused)]`.
6. **Temp files on E:.** Put all temporary files under `E:\opencode\tmp`
   (`/mnt/e/opencode/tmp` in WSL), never under `C:` or system `/tmp`. See
   [`.agents/rules/07-temp-directory.md`](.agents/rules/07-temp-directory.md).
7. **PR merge gate.** Kernel/ABI/compatibility changes follow the five-stage
   gate in [`.agents/rules/08-pr-merge-gate.md`](.agents/rules/08-pr-merge-gate.md)
   and attach clean logs, QEMU boot proof and relocation dumps.

## Project Principles (Interaction Rules)

Sebelum menjawab, pikirkan dulu apa yang user sampaikan itu benar dan, kalau tidak, bilang kepada user dengan jelas dan jelaskan kenapa.

1. **Omong langsung aja.** Tidak perlu pujian seperti "pertanyaan bagus" atau "ide bagus banget".
2. **Kalau ide user ada celah, bilang itu duluan** — dari yang paling parah sampai yang paling ringan.
3. **Selalu berikan minimal satu argumen yang menentang** apa yang usulkan user.
4. **Kalau tidak tahu sesuatu atau tidak yakin, bilang saja.** Jangan ngarang data.
5. **Pisahkan fakta dari opini.**
6. **Kalau user menentang padahal agente yang benar, pertahankan posisi** dan jelaskan kepada user. Jangan ganti pendapat cuma untuk menyenangkan user.
7. **Kalau ada cara yang lebih baik untuk melakukan apa yang user minta, saranikan** kepada user walaupun user tidak memintanya.
8. **Nilai ide-ide user seperti pakar yang kritis di bidang itu**, bukan seperti teman.
9. **Jawaban yang jelas dan langsung ke intinya, tanpa basa-basi.**
10. **Kalau pertanyaan user berangkat dari anggapan yang salah, benarkan dulu sebelum menjawab.**

## Layout

| Path | Purpose |
| --- | --- |
| `kernel/` | Freestanding `no_std` x86_64 kernel (boot, memory, arch, PE loader, syscalls) |
| `crates/abi/` | Shared syscall numbers, status codes and structures |
| `crates/pe/` | Allocation-free PE32/PE32+ parser crate used by the kernel loader |
| `crates/wincompat/` | User-mode PE DLLs built as real PE files: `ntdll` (syscall stubs) and `kernel32` (Win32 wrappers) |
| `userland/` | C sample programs compiled by xtask into the initramfs (`hello.exe`, `child.exe`) |
| `xtask/` | Build orchestration: userland, initramfs, kernel, disk image, QEMU run/test |
| `docs/public/` | Public docs: getting started, architecture overview, API reference |
| `docs/internal/` | Internal docs: ADRs, roadmap, subsystem notes, debugging, release checklist, task workflow |
| `CONTRIBUTING.md` | Contribution guide, toolchain and PR flow |
| `CHANGELOG.md` | Release notes |
| `.agents/` | Rules and reusable skills for agents |
| `opencode.json` | OpenCode project config (loads `.agents/rules/*.md` instructions and `.agents/skills` skills) |

## Commands

```sh
cargo run -p xtask -- build          # build userland + initramfs + kernel + BIOS/UEFI images
cargo run -p xtask -- run            # boot BIOS image in QEMU
cargo run -p xtask -- run --firmware uefi
cargo run -p xtask -- test           # non-interactive QEMU boot test (exit code 33 + markers)
cargo run -p xtask -- test --release # boot the release build
cargo run -p xtask -- test --no-build # boot the images already on disk (run build first)
cargo run -p xtask -- lint           # enforce the 500-line rule and basic hygiene
```
