# Rule 10 — No retroactive license changes

## Rule

No commit, pull request or release may change the license of code that has
already been published under a previously granted license. License changes are
**forward-only**.

## What is forbidden

1. Rewriting, deleting or weakening the license text of an existing release,
   tag, commit or published copy.
2. Backdating a license change, or claiming a new license applied to versions
   distributed before its effective date.
3. Using a new license draft (for example the Shakilla Community Source License
   or the Commercial License while they are drafts) to revoke, narrow or
   retroactively cancel permissions already granted under the previous license.
4. Editing git history (rebase, force-push, filter-branch, `git commit --amend`
   on published commits) to alter license or authorship facts of published
   commits.

## What is allowed

1. Adding a new license to **future** versions or new files, published through
   a separate written transition notice that names the exact release tag or
   commit, the effective date, the covered files and the treatment of existing
   copies.
2. Preserving the old license text for old copies (for example
   `LICENSE-MIT-LEGACY`), which must remain in force for those copies.
3. Changing license metadata of an unpublished, internal-only artifact before
   it is ever published.

## Enforcement

- Review the diff of any PR that touches `LICENSE*`, `COMMERCIAL_LICENSE.md`,
  `CONTRIBUTOR_LICENSE_AGREEMENT.md`, license headers or `Cargo.toml`
  `license`/`license-file` fields against the rule above.
- A retroactive change is rejected and reported; it is never merged, even with
  a green build.
- If a retroactive change is discovered after merge, revert the license effect
  and restore the previously granted permissions; the violation is reported.