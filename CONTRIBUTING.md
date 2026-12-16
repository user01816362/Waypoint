# Contributing

**Status:** Accepted. This workflow applies to the current Rust workspace and native Windows, macOS, and Linux shells. Follow the repository rules before making changes; the current first-release implementation is still incomplete and runtime support is unverified.

## Before work

1. Read [AGENTS.md](AGENTS.md), [CONTEXT.md](CONTEXT.md), [FEATURES.md](FEATURES.md), [the documentation standard](docs/development/documentation-standard.md), and the relevant architecture or decision document.
2. Check whether the user-facing behavior is already in the first-release specification.
3. For new behavior, update the feature contract and write observable acceptance criteria before implementation.
4. Mark assumptions and open decisions. Do not turn a candidate library or upstream claim into an approved dependency without an ADR.

## During work

- Keep manager, game adapter, and game payload responsibilities separate.
- Use one owner per file during parallel work.
- Preserve exact compatibility and evidence labels.
- Keep package downloads and validation outside the target game process.
- Keep user-facing strings, all 91 activity codes, and all 29 manager error codes synchronized across macOS, Windows, and Linux per [the localization guide](docs/development/localization.md), verified by `.github/scripts/check_activity_resources.py` and `.github/scripts/check_error_resources.py`.
- Avoid changing product scope, accepted architecture decisions, or supported-platform claims as incidental implementation details.
- Update the canonical docs in the same change as behavior they describe.

## Review hand-off

Include changed files, the feature IDs addressed, evidence sources/revisions, assumptions, unresolved questions, and every check actually performed. Do not claim a build, test, runtime check, or platform support that was not exercised.

## Licensing

The Cargo workspace currently declares `UNLICENSED`, and the repository has no license file. Do not copy or redistribute code from third-party repositories or external sources until their licenses and compatibility with Waypoint's eventual distribution license are reviewed. Do not present Waypoint itself as open source until its owner selects and publishes a license.
