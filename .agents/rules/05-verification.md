# Rule 05 — Verify before claiming done

## Minimum verification

For any kernel, ABI or userland change:

1. `cargo run -p xtask -- lint` passes (500-line rule, hygiene, and the
   no-`unwrap`/`expect` guard for kernel and compatibility code).
2. `cargo check -p shakilla-kernel --target x86_64-unknown-none` passes with **0 warnings** and **0 errors**.
3. `cargo run -p xtask -- test` passes: the image boots in QEMU, reaches the success
   marker on the serial console and exits with QEMU isa-debug-exit code 33.
4. Report the real observed serial output or exit code in the final answer.

**⚠️ ZERO WARNINGS AND ZERO ERRORS REQUIRED**

- Warning count must be **zero** before claiming completion.
- Error count must be **zero** before claiming completion.
- Fix warnings with the right technique (delete unused code, prefix intentionally unused
  variables with `_`, or use an item-level `#[allow(dead_code)]` only for code that is
  genuinely unused but scheduled for a future task). Do not silence them with module-wide
  blanket attributes such as `#![allow(unused)]`.
- **Never** sacrifice performance or security just to remove a warning — always look for a
  solution that preserves code integrity.

Never say "it boots", "it runs" or "it works" based only on compilation.

## Tests for new behaviour

- New syscall or Win32 API: add or extend a sample program under `userland/samples/`
  that exercises it and prints a recognizable marker (for example `HELLO_OK`).
- Expected markers for the default boot are embedded in the sample and checked by
  `xtask test` (serial must contain `USER_EXIT_OK` and the sample markers).
- A failing sample must produce a clear serial diagnostic (vector, error code, RIP,
  CR2 for page faults) and a non-zero QEMU exit status.

## Debugging tools

- `cargo run -p xtask -- run -- -d int,cpu_reset` for QEMU exception tracing.
- `cargo run -p xtask -- run --release` for optimized builds.
- `BOOT_DELAY`/extra QEMU args can be appended after `--`.

## Scope honesty

- Record unimplemented or stub APIs in `docs/public/api-reference.md` and roadmap
  items in `docs/internal/roadmap.md`.
- Do not add a compatibility claim to docs without a matching test.
