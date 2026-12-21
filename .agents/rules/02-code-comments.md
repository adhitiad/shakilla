# Rule 02 — Code comments

## Language

All comments, doc comments, identifiers, log messages and commit messages are in
**English**. The conversation with the user stays in Indonesian.

## What a good comment contains

- **Why**, not **what**. The code already says what it does.
- Invariants, hardware constraints, ABI references, Windows structure offsets,
  security requirements, non-obvious ordering.
- Public items (`pub`) in the kernel, the ABI crate and userland DLLs get a short
  doc comment describing purpose and contract.

## Required special comments

- Every `unsafe` block that is not trivially sound starts with a `// SAFETY: ...`
  comment explaining why the preconditions hold.
- Every block of inline assembly (`asm!`, `naked_asm!`, `global_asm!`) states its
  contract: inputs, outputs, clobbers, which ABI/MSR/structure layout it relies on,
  and whether interrupts or the GS base are assumed.
- Structure layouts that mirror Windows or x86_64 hardware carry the source layout
  (for example `TEB + 0x60 -> PEB`, `NT_TIB.StackBase`) and the offset of each field
  that matters.

## What not to write

- No commented-out code; delete it, git remembers.
- No change logs or "changed on date" notes inside source files.
- No noise like `// increment counter` or `// loop over items`.
- No comments that contradict the code; stale comments are bugs.

## Example

```rust
// SAFETY: The caller guarantees `va` is page aligned and mapped in `cr3`; the
// physical-memory offset mapping is active for all kernel page-table reads.
unsafe fn read_pte(cr3: u64, va: u64) -> u64 { ... }
```
