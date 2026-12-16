# Agent instructions

Waypoint is an early implementation. Read the product scope and relevant architecture docs before editing implementation or product behavior. The README and current source tree describe what exists; feature and architecture documents describe the intended first release.

## Required context

- [README.md](README.md) for project identity and constraints.
- [CONTEXT.md](CONTEXT.md) for product terminology and user-facing versus internal naming.
- [FEATURES.md](FEATURES.md) for the first-release feature contract.
- [First-release scope](docs/product/first-release-scope.md) for target assumptions and release blockers.
- [Architecture](docs/architecture/overview.md) for process and runtime boundaries.
- [UI and UX](docs/architecture/ui-ux.md) when changing launcher or in-game menu behavior.
- [Game discovery](docs/architecture/game-discovery.md) when changing store or folder scanning.
- [Catalogs and updates](docs/architecture/catalogs.md) when changing package search, resolution, or updates.
- [Package transactions and recovery](docs/architecture/package-transactions.md) when changing package staging, deployment, verification, or recovery.
- [Profile scope](docs/architecture/profile-scope.md) when changing profile targeting, import/export, or folder sync.
- [Waypoint app updates](docs/architecture/app-updates.md) when changing app update checks, staging, or offline update recovery.
- [Loading and injection](docs/architecture/loading-and-injection.md) when changing game/runtime integrations.
- [Repository layout](docs/architecture/repository-layout.md) when adding source, platform, or packaging directories.
- [Localization guide](docs/development/localization.md) when adding or modifying user-facing strings, activity codes, or manager error codes.
- [Agent workflow](docs/development/agent-workflow.md) for delegation and hand-off rules.

## Working rules

- Keep product behavior and game integration in Rust. Use the selected operating system's native controls for the manager UI.
- Keep the launcher outside the game process. Treat the in-game payload as a separate game-specific artifact.
- Put OS-specific UI/OS API code under `platform/<os>` and packaging/signing code under `packaging/<os>`; keep shared product behavior in Rust crates.
- Treat Windows C++/WinRT and macOS Swift as UI/integration glue only. Do not place product logic or payload behavior in those shells.
- Use **Presets** in user-facing UI and user guides while keeping `profile` in persisted schemas, Rust types, and versioned ABI commands.
- Keep all 91 activity codes and 29 manager error codes synchronized across macOS, Windows (`Diagnostics.cpp` and 103 `Resources.resw` keys), and Linux, verified by `.github/scripts/check_activity_resources.py` and `.github/scripts/check_error_resources.py`.
- Build and package on GitHub-hosted runners. Do not run app builds on the developer Mac; use local inspection/editing only unless the project owner explicitly changes this constraint.
- Do not add general-purpose process instrumentation, universal injection, stealth, anti-cheat/DRM bypass, or OS-protection bypass to the player-facing release.
- Support only exact game/build/OS/CPU/runtime/loader combinations with recorded runtime evidence. Unknown or conflicting evidence fails closed.
- The Rust-only game-load path is a release blocker until verified. Do not claim support without a verified adapter.
- Read current source and authoritative docs before asserting implementation, compatibility, API support, or performance.
- Before using or changing a library/platform API, consult current official documentation through Context7 where available; record the source and version/date for platform decisions. Use stable APIs only and treat deprecation warnings in Waypoint-owned code as errors. Do not call an API current merely because an older report uses it.
- Make one source of truth per product decision. Update the canonical spec and link to it; do not duplicate requirements across docs.
- Assign one writer per file when delegating. Review all agent output and the final diff yourself.
- Report only checks actually performed. Never label code `Verified` from a source review or compile alone.
- Keep changes bounded and state changed paths, evidence, assumptions, unresolved decisions, and verification results in hand-offs.

## Documentation pointer

Read [the documentation standard](docs/development/documentation-standard.md) when creating or revising project documentation. `AGENT.md` is a pointer to this file, not a second rule set.
