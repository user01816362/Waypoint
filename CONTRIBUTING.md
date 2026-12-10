# Contributing

**Status:** contribution workflow for the planning scaffold. Implementation conventions may be extended when the Rust workspace is created.

## Before work

1. Read [AGENTS.md](AGENTS.md), [FEATURES.md](FEATURES.md), and the relevant architecture or decision document.
2. Check whether the user-facing behavior is already in the first-release specification.
3. For new behavior, update the feature contract and write observable acceptance criteria before implementation.
4. Mark assumptions and open decisions. Do not turn a candidate library or upstream claim into an approved dependency without an ADR.

## During work

- Keep manager, game adapter, and game payload responsibilities separate.
- Use one owner per file during parallel work.
- Preserve exact compatibility and evidence labels.
- Keep package downloads and validation outside the target game process.
- Avoid changing product scope, accepted architecture decisions, or supported-platform claims as incidental implementation details.
- Update the canonical docs in the same change as behavior they describe.

## Review hand-off

Include changed files, the feature IDs addressed, evidence sources/revisions, assumptions, unresolved questions, and every check actually performed. Do not claim a build, test, runtime check, or platform support that was not exercised.

## Licensing

No software license has been selected yet. Do not copy or redistribute code from the research checkouts until its license and compatibility with the chosen distribution are reviewed.
