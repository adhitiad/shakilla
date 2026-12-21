---
name: split-large-file
description: Procedure to split a source file that is near or over the 500-line limit without changing behaviour.
---

# Skill: split a large file

## Trigger

- `cargo run -p xtask -- lint` reports a file over 500 lines, or
- a file is around 450 lines and you are about to add code to it.

## Steps

1. **Read the whole file** and list its responsibilities (e.g. "PE header parsing",
   "section mapping", "import resolution").
2. **Choose seams** — split by responsibility, not by line count. Keep tightly
   coupled private helpers in the same module.
3. **Create sibling files** under a folder module when there are 2+ parts:
   ```text
   loader/
     mod.rs        # re-exports + orchestration
     pe.rs         # header/section parsing
     map.rs        # section mapping into the address space
     imports.rs    # import resolution + export tables
     reloc.rs      # base relocations
   ```
4. **Move code mechanically** — keep names and behaviour identical. Change visibility
   to `pub(crate)` or `pub(super)` as needed. Re-export public items from `mod.rs` so
   callers do not change.
5. **Keep statics/constants near their users**; move shared constants to `mod.rs` or a
   small `types.rs`.
6. **Build and test** — `cargo run -p xtask -- lint && cargo run -p xtask -- test`.
7. **Report** the split (old file -> new files with line counts) in your final answer.

## Rules of thumb

- 100-350 lines per file is a healthy size for this kernel.
- One public entry point per module plus its private helpers is ideal.
- Do not create a "misc" or "utils" dumping ground; each helper belongs somewhere
  meaningful.
- Never leave dead code behind; delete what was replaced.
