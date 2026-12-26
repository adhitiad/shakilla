# Shakilla OS

Shakilla is a from-scratch x86_64 operating system written in Rust. It has its
own freestanding `no_std` kernel and a Windows-compatible user-mode personality:
real PE32+ `.exe` programs run in ring 3, import real PE DLLs such as
`kernel32.dll`, and reach the kernel through `ntdll.dll` syscall stubs.

## Product direction

**Shakilla is the operating system; applications are workloads used to prove what
the operating system can run.** The Windows-compatible user-mode environment is
one subsystem of Shakilla, not a claim that the whole OS is already a Windows
replacement.

Third-party projects and applications listed in the engineering research are
test candidates, not Shakilla components, bundled applications, dependencies,
or proof of compatibility. A program is not considered to run merely because
its source code exists, it compiles, its PE headers parse, or the loader maps it.
The guest must actually execute it and produce recorded evidence for the
defined test scenario.

Use the internal
[Application Compatibility Workload Register](docs/internal/application-compatibility-workloads.md)
to distinguish candidates from programs that have been loaded, executed, or
conformance-tested. Compatibility claims must stay within the exact binary,
API surface, scenario, firmware, and test environment that passed.

Subsystem-level status, its evidence and the last verified commit are kept in
[docs/internal/status.md](docs/internal/status.md).

## Current status

Milestone 0 documents the baseline boot-to-user-mode execution path under QEMU.
BIOS and UEFI are separate verification targets; their current pass/fail state
must be taken from the latest GitHub Actions run for the exact commit being
reviewed. The example serial markers below describe the expected baseline
success trace. They are not, by themselves, proof that the latest CI run passed.

1. The bootloader (`bootloader` 0.11.17) loads the kernel and supplies memory
   map + physical-memory direct map.
2. The kernel initializes COM1 serial console, GDT/TSS, IDT, 8259 PIC, PIT,
   physical frame allocator, kernel heap, syscall MSRs and SSE.
3. The embedded initramfs (`SHAKFS01`) provides `System32/ntdll.dll`,
   `System32/kernel32.dll`, `Apps/hello.exe`, `Apps/child.exe`,
   `Apps/tls_fixture.exe` (the generated TLS-callback fixture) and
   `Data/sample.txt`.
4. The PE loader maps the images, applies base relocations and resolves imports
   by name/ordinal.
5. The kernel builds TEB/PEB/process parameters, switches to the process page
   table and enters `hello.exe` in ring 3 via `IRETQ`.
6. `hello.exe` writes through `kernel32!WriteFile` -> `ntdll!NtWriteFile` ->
   kernel syscall, allocates/frees memory, queries the performance counter,
   checks PID/TID and exits with `ExitProcess(0)`.

The serial markers the `test` command requires (exactly the entries of
`REQUIRED_MARKERS` in `xtask/src/qemu/mod.rs`) are:

```txt
KERNEL_OK
CPU_INFO_OK
CLOCK_OK
CLOCK_FALLBACK_OK
BENCH_SELFTEST_OK
BLOCK_IO_OK
STORAGE_BENCHMARK_OK
META_OK
FASTMEM_OK
SMP_SCALE_OK
MEM_SELFTEST_OK
TELEMETRY_OK
TRACE_OK
HELLO_PE_OK
MEM_STRESS_OK
VM_REGION_OK
DEMAND_ZERO_OK
CMDLINE_OK
VALLOC_OK
VFREE_OK
QPC_OK
IDS_OK
THREAD_OK
THREAD_WAIT_OK
FS_READ_OK
EVENT_OK
RESUME_THREAD_OK
TLS_OK
WAIT_MULTI_OK
PREEMPT_OK
FPU_OK
PRIORITY_OK
THREAD_STRESS_OK
CONFORM_ALL_OK
LIFECYCLE_OK
CHILD_OK
TLS_CALLBACK_OK
FS_PERSIST_OK
FS_DISK_FULL_OK
FS_IO_ERROR_OK
USER_EXIT_OK
UVC_SELFTEST_OK
UVC_NEGOTIATE_OK
UVC_CONSUMER_OK
UVC_MJPEG_OK
USB_DESCRIPTOR_SELFTEST_OK
USB_ENUMERATION_OK
XHCI_OK
XHCI_HID_INPUT_OK
DRIVER_MODEL_OK
IRQ_TIMEOUT_OK
VIRTIO_BLK_OK
VIRTIO_NET_OK
NETWORK_TEST_OK
POWER_DISCOVERY_OK
SLEEP_PATH_OK
RESTART_PATH_OK
DRIVER_SUSPEND_RESUME_OK
BOOT_MENU_OK
AHCI_OK
NVME_OK
FRAMEBUFFER_OK
AUDIO_OK
MSI_OK
[xtask] QEMU exit code: 33
```

The stdin scenario additionally prints `STDIN_READY` before the injected byte
and `STDIN_OK` after it; a `STDIN_FAIL` marker fails the run.

`CONFORM_ALL_OK` is printed by the in-repo Windows-compatibility conformance
suite (`userland/samples/conformance.c`, `conformance_fs.c`, linked into
`Apps/hello.exe`): every documented success and failure path of the
compatibility matrix is checked in one boot, and any failed check prints
`CONFORM_FAIL <name>`, which fails the run. The suite is the executable
evidence behind the `Tested` rows of
[docs/public/api-reference.md](docs/public/api-reference.md).

Only a small subset of Windows is implemented so far. See
[docs/public/api-reference.md](docs/public/api-reference.md) for the exact API
surface and [docs/internal/roadmap.md](docs/internal/roadmap.md) for what is
planned; nothing on the roadmap should be assumed to work yet.

## Task Structure & Roadmap

Shakilla's engineering backlog is tracked under `docs/internal/in-progress/`
with **48 planning tasks** plus **6 WinRust sub-tasks** (TASK-22a through
TASK-22f). Major capability clusters:

| Cluster | Tasks | Focus |
| --------- | ------- | ------- |
| Kernel Foundation | TASK-01 through TASK-17 | Boot, memory, scheduler, driver model |
| Windows UI/UX | TASK-23 through TASK-39 | Desktop, shell, graphics, apps |
| Linux Compatibility | TASK-40 through TASK-46 | Package repos, users, services, shell |
| Default Apps | TASK-22 plus TASK-22a-22f | WinRust, RSCode, Craft apps, security |
| Security Tools | TASK-48 | Hydra, Nmap, Nikto, Sqlmap (authorized testing only) |

Default applications are registered in the [Application Compatibility
Workload Register](docs/internal/application-compatibility-workloads.md) and
are all **optional during OS installation** and **uninstallable after
installation**. Current candidates include WinRust (shell), RSCode (code
editor), ArtCraft Launcher, ArtCraft Crafting Suite (Word Craft, Grid Craft,
PDF Craft, Deck Craft). Auto-update can be enabled or disabled by the user
through System Preferences.

## Layout

| Path | Purpose |
| --- | --- |
| `kernel/` | Freestanding `no_std` x86_64 kernel: boot, arch, memory, initramfs, PE loader, Windows environment, syscalls |
| `crates/abi/` | Shared syscall numbers, NTSTATUS codes, handle constants and structures |
| `crates/pe/` | Allocation-free PE32/PE32+ header parser used by the kernel loader |
| `crates/wincompat/` | User-mode PE DLLs: `ntdll` (syscall stubs) and `kernel32` (Win32 wrappers) |
| `userland/` | C sample programs (`hello.c`, `child.c`) and the compatibility conformance suite (`conformance.h`, `conformance.c`, `conformance_fs.c`), compiled by xtask into the initramfs |
| `xtask/` | Build, lint, initramfs packing, disk image creation and QEMU runner |
| `docs/public/` | Public docs: getting started, architecture overview, API reference |
| `docs/internal/` | Internal docs: ADRs, roadmap, subsystem notes, debugging, release checklist, task workflow |
| `CONTRIBUTING.md` | Contribution guide, toolchain and PR flow |
| `CHANGELOG.md` | Release notes |
| `.agents/` | Rules and reusable skills for agents working in this repository |
| `opencode.json` | OpenCode project config: loads `.agents/rules/*.md` as instructions and `.agents/skills` as skills |

## Prerequisites

- Rust nightly as pinned by `rust-toolchain.toml` with targets
  `x86_64-unknown-none`, `x86_64-unknown-uefi`, `x86_64-pc-windows-msvc` and
  component `rust-src`.
- MinGW-w64 `gcc` and `dlltool` on `PATH` (used to build the C sample and its
  import library).
- `qemu-system-x86_64`. On Windows, native QEMU is used if found (`QEMU` env
  var or `PATH`); otherwise xtask falls back to WSL with QEMU installed inside
  the chosen distribution.
- For UEFI runs: OVMF firmware files. Under WSL the runner expects
  `/usr/share/OVMF/OVMF_CODE_4M.fd` and `OVMF_VARS_4M.fd`; native runs read
  `SHAKILLA_OVMF_CODE` / `SHAKILLA_OVMF_VARS` or the default install path.

## Commands

```sh
cargo run -p xtask -- lint                      # 500-line limit + hygiene checks
cargo run -p xtask -- build                     # userland -> initramfs -> kernel -> BIOS + UEFI images
cargo run -p xtask -- test                      # BIOS boot test, expects QEMU exit code 33
cargo run -p xtask -- test --firmware uefi      # UEFI boot test
cargo run -p xtask -- test --release            # boot the release build
cargo run -p xtask -- test --no-build           # reuse the images already built (no rebuild)
cargo run -p xtask -- run                       # interactive serial console (BIOS)
cargo run -p xtask -- run --firmware uefi       # interactive serial console (UEFI)
cargo run -p xtask -- run -- -- -d int          # extra QEMU arguments after `--`
```

Environment variables:

| Variable | Default | Meaning |
| --- | --- | --- |
| `QEMU` | auto-detected | Path to a native `qemu-system-x86_64` binary |
| `SHAKILLA_WSL_DISTRO` | `Ubuntu` | WSL distribution used when QEMU is not native |
| `SHAKILLA_QEMU_TIMEOUT` | `30` | Non-interactive QEMU timeout in seconds |
| `SHAKILLA_STDIN_PORT` | `45458` | COM2 chardev socket port used to inject the stdin test byte |
| `SHAKILLA_MONITOR_PORT` | `45459` | QEMU HMP monitor TCP port used to inject the `sendkey h` HID event |
| `SHAKILLA_OVMF_CODE` | `C:\Program Files\qemu\share\OVMF_CODE_4M.fd` | Native UEFI code image |
| `SHAKILLA_OVMF_VARS` | `C:\Program Files\qemu\share\OVMF_VARS_4M.fd` | Native UEFI variables template |

Temporary files for agents and tools go under `E:\opencode\tmp` (`/mnt/e/opencode/tmp`
in WSL), never under `C:`. OpenCode's global service has `TEMP`, `TMP` and `TMPDIR`
set to that directory, so its own temp path resolves to `E:\opencode\tmp\opencode`.

The non-interactive test requires every entry in `REQUIRED_MARKERS`
(`xtask/src/qemu/mod.rs`), including the UVC boot self-test markers
`UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK` and `UVC_MJPEG_OK`,
rejects failure/exception markers, and requires QEMU's `isa-debug-exit`
status 33.

## Continuous integration

GitHub Actions workflows live under `.github/workflows/` and share the setup
action in `.github/actions/setup` (pinned Rust nightly, MinGW-w64 `gcc`/`dlltool`,
QEMU and OVMF on `ubuntu-latest`):

| Workflow | Trigger | Checks |
| --- | --- | --- |
| `ci.yml` | push, pull request, manual | `xtask lint`, clippy for kernel/PE/ABI/Win32 DLLs, BIOS and UEFI QEMU boot tests, PE relocation evidence artifact |
| `release.yml` | `v*` tag, manual | lint, BIOS + UEFI boot tests, release build, packaged images/DLLs and GitHub Release publication |

Local ignore rules and line-ending/binary attributes are defined in
`.gitignore` and `.gitattributes`.

## Documentation

- [docs/public/getting-started.md](docs/public/getting-started.md) — setup and first build
- [docs/public/architecture-overview.md](docs/public/architecture-overview.md) — boot flow, memory layout, GDT/IDT, syscall table, PE loader, TEB/PEB setup
- [docs/public/api-reference.md](docs/public/api-reference.md) — implemented Win32/NT APIs, stubs and PE limitations
- [docs/internal/](docs/internal/README.md) — ADRs, roadmap, subsystem notes, debugging, release checklist, task workflow
- [CONTRIBUTING.md](CONTRIBUTING.md) — toolchain, code conventions and PR flow
- [CHANGELOG.md](CHANGELOG.md) — release notes
- [AGENTS.md](AGENTS.md) — rules for agents editing this repository

## Licensing status

The Shakilla Community Source License in [LICENSE](LICENSE), the
[Contributor License Agreement](CONTRIBUTOR_LICENSE_AGREEMENT.md), and the
[Commercial License](COMMERCIAL_LICENSE.md) are **draft proposals only** and
are not effective agreements.

The repository previously published the project under MIT. The prior MIT text
is preserved in [LICENSE-MIT-LEGACY](LICENSE-MIT-LEGACY). These drafts do not
revoke or retroactively narrow permissions already granted under MIT. The
proposed source-available model must not be activated until the rights holder,
ownership of existing code, contributor permissions, third-party components,
and transition date have been reviewed and approved. Public GitHub hosting
also permits platform-level viewing and forking under GitHub's Terms of Service.

## License review references

- [GitHub — Licensing a repository](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository)
- [GitHub Terms of Service](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service)
- [PolyForm Strict License 1.0.0](https://polyformproject.org/licenses/strict/1.0.0) (reference only; Shakilla's draft is a custom license and is not PolyForm Strict)

The source ownership review and exact Rust dependency license inventory are documented in [the source-code ownership audit](docs/internal/audit/2026-12-21-source-code-ownership-audit.md) and [the dependency license inventory](docs/internal/audit/2026-12-21-rust-dependency-license-inventory.md). The reviews are repository-level evidence checks; they do not certify rights in every line of code. The proposed licenses remain inactive drafts.

## Star History

[![Star History Chart](https://api.star-history.com/chart?repos=adhitiad/shakilla&type=date&legend=top-left)](https://www.star-history.com/?repos=adhitiad%2Fshakilla&type=date&legend=top-left)
