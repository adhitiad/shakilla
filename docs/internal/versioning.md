# Shakilla Version Naming

This is the authoritative version-naming convention for Shakilla release tags,
the `CHANGELOG.md` and every version reference in the repository. Shakilla uses
Semantic Versioning with an optional pre-release tag.

## Format

```
vMAJOR.MINOR.PATCH[-PRERELEASE]
```

| Component | Position | Meaning |
| --- | --- | --- |
| `MAJOR` | first | Major release. Incremented for major milestones or breaking changes to the documented compatibility surface. |
| `MINOR` | second | Minor release. Incremented for new, backward-compatible features. |
| `PATCH` | third | Bug fixes and the starting point. Incremented for bug fixes; `x.y.1` is the conventional starting point of a new line. |
| `PRERELEASE` | suffix | Optional tag: `alpha`, `beta`, `rc`, or none for a stable release. |

The pre-release tag narrows in this order: `alpha` (early/internal), `beta`
(feature-complete, bug-hunting), `rc` (release candidate), then no tag
(stable). A stable release is the same `MAJOR.MINOR.PATCH` without a suffix.

## Examples

| Version | Meaning |
| --- | --- |
| `v0.0.1-alpha` | Starting point; early internal testing |
| `v0.0.1-beta` | Feature-complete; hunting bugs |
| `v0.0.1-rc` | Release candidate |
| `v0.0.1` | Stable release of the starting line |
| `v0.1.0` | First minor release |
| `v1.0.0` | First major release |

## Git tags

- Tag format is `v<version>`, for example `v0.0.1-alpha`.
- `.github/workflows/release.yml` triggers on `v*` tags and derives the release
  version label from the tag name.

## Cargo crate versions

- Every crate `version` field uses the same `MAJOR.MINOR.PATCH[-PRERELEASE]`
  form. Cargo accepts pre-release identifiers, so `0.0.1-alpha` is valid.
- The crate version and the release tag must agree for a given release.

## Changelog

- `CHANGELOG.md` follows Keep a Changelog.
- In-development work stays under `## [Unreleased]`.
- Each released version gets a `## [vX.Y.Z[-tag]] - YYYY-MM-DD` heading that
  matches its git tag exactly.