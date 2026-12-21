# Release Checklist

Run before opening or merging a release PR and before tagging a version. Every
item maps to the PR merge gate in `.agents/rules/08-pr-merge-gate.md`.

## 1. Compile and lint

- [ ] `cargo run -p xtask -- lint` — 500-line limit, hygiene, no
      `unwrap()`/`expect()` in kernel/PE/compatibility code; exit 0.
- [ ] `cargo check -p shakilla-kernel --target x86_64-unknown-none` — clean.
- [ ] `cargo clippy -p shakilla-kernel --target x86_64-unknown-none` — no
      errors; new warnings triaged.
- [ ] `cargo clippy -p shakilla-pe` — clean.
- [ ] `cargo run -p xtask -- build` — userland DLLs, `hello.exe`, initramfs,
      kernel, BIOS and UEFI images all built.

## 2. Binary and relocation evidence

For every touched PE image (`.exe`, `.dll`):

- [ ] `llvm-readobj --file-headers --sections --relocations <image>` shows
      DOS `MZ`, NT `PE\0\0`, the section table and an import directory.
- [ ] The base-relocation table (Data Directory 6) is valid, or the change
      explicitly notes the image loads at its preferred base with no
      relocation table.

## 3. QEMU boot verification

- [ ] `cargo run -p xtask -- test` — serial markers present and QEMU exit
      code 33.
- [ ] `cargo run -p xtask -- test --firmware uefi` — same result under UEFI
      (required for boot, memory-layout and loader changes).
- [ ] No kernel panic, exception dump or page fault in the serial log.

## 4. Size and macro review (when relevant)

- [ ] `cargo bloat --release -p shakilla-kernel` reviewed for unexpected
      growth from new libraries.
- [ ] `cargo expand` checked when new macros or `#[no_mangle]` exports are
      introduced, to confirm no name mangling or layout change.

## 5. Documentation and release notes

- [ ] [CHANGELOG.md](../../CHANGELOG.md) updated under `[Unreleased]` (or the
      new version).
- [ ] Public docs updated: [README.md](../../README.md),
      [docs/public/architecture-overview.md](../public/architecture-overview.md),
      [docs/public/api-reference.md](../public/api-reference.md),
      [docs/public/getting-started.md](../public/getting-started.md).
- [ ] Internal docs updated: [roadmap.md](roadmap.md), affected ADRs in
      [adr/](adr/), subsystem notes in [subsystems/](subsystems/).
- [ ] Task moved to [done/README.md](done/README.md) with its evidence.
- [ ] Version/tag created only after all boxes above are checked.
