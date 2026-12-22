# Rule 09 — License and dependency audit

## Rule

Every change to dependencies, code files or release artifacts must pass the
license audit gates below before merge. Analysis is based only on tool results
(`cargo deny`, `cargo audit`, commit logs); never speculate about a license or
CLA status. If the status is unverified, state "unverified" and do not guess.

## Dependency verification (recursive)

1. `cargo deny check` must pass on the whole workspace (licenses, bans,
   advisories, sources). The `deny.toml` allow list is the policy: any license
   not listed fails, including GPL/AGPL/LGPL.
2. Verification is recursive: the check walks the full dependency graph in
   `Cargo.lock`, not just direct dependencies. A new direct dependency pulls in
   its whole transitive tree, so the gate must run on every dependency change.
3. Strong copyleft (GPL-2.0, GPL-3.0, AGPL-2.0, AGPL-3.0, LGPL, and any
   copyleft-only expression) is banned. A crate whose license expression is an
   OR may be used only when a permissive alternative from the allow list exists;
   record the selected option in the dependency inventory.
4. `cargo audit` must be run for security advisories. Warnings (for example an
   unmaintained crate) are recorded but do not block by themselves.

## Module hierarchy audit

Core subsystems must not be contaminated by incompatible dependencies:

| Layer | Paths | Rule |
| --- | --- | --- |
| ABI | `crates/abi` | No third-party dependencies at all; `cargo deny` must stay clean with zero external crates here. |
| PE parser | `crates/pe` | No third-party dependencies; parser stays allocation-free and license-clean. |
| Kernel core | `kernel/src/{arch,loader,memory,sched,syscalls}` | Only the audited direct deps (`bootloader_api`, `linked_list_allocator`, `spin`); any new dep needs a license audit and a one-line justification in `docs/public/architecture-overview.md`. |
| Wincompat | `crates/wincompat/*` | Only `shakilla-abi`; no third-party crates. |

A dependency that would place a copyleft or unlisted license inside these layers
is rejected regardless of how small it is.

## New code files

Every new hand-written source file must carry the dual-license clause in its
header: the SPDX identifier plus the copyright line, and a statement of the
open-source license and the commercial licensing path. Until the final license
policy is approved, new files use the effective license text already in force
(`LICENSE-MIT-LEGACY`) and reference `COMMERCIAL_LICENSE.md` for the commercial
path. Do not assert a license identifier that is not yet effective.

Required header for a new Rust file (C uses `/* ... */`):

```rust
// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.
```

The SPDX identifier must name a license that is actually in force. A draft
license (SCSL) may be referenced as a future path but must not be asserted as
the file's effective identifier.

## Third-party notices

Third-party copyright and license notices must be included **without
modification** in every release artifact and source bundle. Notices are never
trimmed, rewritten or replaced by Shakilla text. If a dependency's notice
cannot be included unmodified, the dependency is rejected.

## CLA verification before merge

Before a PR is merged, verify the contributor's CLA status:

1. Identify every author of the PR from commit metadata.
2. Check the project's CLA records (activation notice and signed agreements).
3. If a contributor has no verified CLA record, block the merge and report the
   contributor. The CLA document is currently a draft and not effective; do not
   treat its presence in the repository as an activated process.

## Automatic blocking

If any gate above fails (unlisted license, copyleft dependency, missing notice,
unverified CLA, retroactive license change), the agent must block the PR
automatically and report the offending dependency name or contributor. A
violation is never merged on the strength of a passing build alone.