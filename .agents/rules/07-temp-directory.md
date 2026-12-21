# Rule 07 — Temp directory

## Rule

All temporary files created while working on Shakilla go under **`E:\opencode\tmp`**
(inside WSL: `/mnt/e/opencode/tmp`), never under `C:` or the system `/tmp`.
This applies to every agent and tool: logs, scratch scripts, downloaded archives,
tool output and build experiments that are not part of the repository.

## Details

- OpenCode's own temporary directory resolves to `E:\opencode\tmp\opencode`
  because the global OpenCode service sets `TEMP`, `TMP` and `TMPDIR` to
  `E:\opencode\tmp`; the user-level Windows environment variables use the same base.
- Use unique subdirectories or file names under `E:\opencode\tmp` so concurrent
  agents do not collide. Remove only the temporary files you created when finished.
- Repository deliverables and test outputs that the build/test workflow expects
  stay inside the repository (`target/`, `docs/`, etc.); never place source files
  or deliverables in the temp directory.
- If a tool hardcodes a `C:` temp path, override its temp/cache setting or report
  the issue; do not silently write temporary files to `C:`.
