# Rule 05 — Verify before claiming done

## Minimum verification

For any kernel, ABI or userland change:

1. `cargo run -p xtask -- lint` passes (500-line rule, hygiene, and the
   no-`unwrap`/`expect` guard for kernel and compatibility code).
2. `cargo check -p shakilla-kernel --target x86_64-unknown-none` passes with **0 warnings** and **0 errors**.
3. `cargo run -p xtask -- test` passes: the image boots in QEMU, reaches the success
   marker on the serial console and exits with QEMU isa-debug-exit code 33.
4. Report the real observed serial output or exit code in the final answer.

**⚠️ HARUS 0 WARNING DAN 0 ERROR**

- Warning count harus **nol** sebelum claim selesai
- Error count harus **nol** sebelum claim selesai
- **Usahakan wajib 0 warning dengan tidak menurunkan performa dan security** - warning tidak boleh di-ab-abikan tanpa perbaikan yang tepat
- Perbaiki dengan teknik yang tepat (hapus kode yang tidak terpakai, tambahkan underscore prefix untuk variabel yang disengaja, atau gunakan attribute yang tepat seperti `#[allow(dead_code)]` hanya untuk kode yang memang belum dipakai tapi dijadwalkan untuk Task masa depan)
- **Pernah** menurunkan performa atau security hanya untuk menghilangkan warning - selalu cari solusi yang menjaga integritas kode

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
