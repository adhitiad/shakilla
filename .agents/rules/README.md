# Shakilla agent rules

These rules are mandatory for every agent and contributor. They are split into one
file per topic so each rule file stays short and easy to load.

| File | Topic |
| --- | --- |
| [01-file-size.md](01-file-size.md) | Hard 500-line limit and how to split files |
| [02-code-comments.md](02-code-comments.md) | English comments, SAFETY notes, asm docs |
| [03-simplicity.md](03-simplicity.md) | Simple, readable code without losing capability |
| [04-architecture.md](04-architecture.md) | Kernel/userland boundaries and Windows-compat layering |
| [05-verification.md](05-verification.md) | Build, boot and verify before claiming done |
| [06-language-and-docs.md](06-language-and-docs.md) | Language policy and documentation sync |
| [07-temp-directory.md](07-temp-directory.md) | Temporary files go under `E:\opencode\tmp` |
| [08-pr-merge-gate.md](08-pr-merge-gate.md) | Five-stage PR merge gate with required evidence |
| [09-license-audit.md](09-license-audit.md) | Dependency license audit, copyleft ban, CLA gate, third-party notices |
| [10-license-retroactivity.md](10-license-retroactivity.md) | No retroactive license changes on published code |

Precedence: a direct instruction from the user overrides these rules for the current
task; everything else in this folder still applies.

Related skills live in [`.agents/skills/`](../skills/README.md).
