# Waypoint

Waypoint is a cross-platform game mod manager in development. It is being built to help players find supported game installations, organize mod profiles, manage packages, and launch games with a clear view of compatibility and recovery status.

## Product

- **Game library:** detect supported installations, show compatibility details, and keep multiple installations organized.
- **Profiles:** create, copy, switch, import, and export isolated mod setups with their own settings.
- **Mods and catalogs:** browse packages, inspect versions and dependencies, work offline with cached information, and manage updates.
- **Safe changes:** review package contents, apply changes through recoverable transactions, and restore files managed by Waypoint.
- **Launch and recovery:** play normally or with a supported mod setup, work offline, and recover interrupted changes.
- **Diagnostics:** review operation history and prepare a redacted support report.
- **Native desktop experience:** use platform controls on Windows, macOS, and Linux, with keyboard and accessibility support.
- **Game menu:** provide a separate in-game menu for each game integration that has been verified.

## Development status

Waypoint is in active development. This section is the canonical summary of what is implemented in source versus what remains incomplete.

**Implemented in source (shared Rust core + macOS, Windows, and Linux native shells):**

- **Workspace & library:** Steam, Windows Epic Launcher `.item` manifests, optional Heroic (Epic/GOG) metadata, and local game/collection folder scanning with 1-click Play (Steam handoff & macOS local `.app` launch) and Manage Mods workflows.
- **Profiles & portability:** installation-scoped profiles, revision history and restore, JSON export/import, portable ZIP archives with selected local packages (compatible with filesystems without hard links), and lock-guarded folder sync with conflict resolution.
- **Mods, catalogs & configuration:** catalog source management (including curated Thunderstore communities), cached search, target-aware SemVer dependency resolution, digest-verified staging in private storage, optional user-confirmed transactional game-folder deployment and vanilla restore (with Thunderstore/BepInEx/MelonLoader layout normalization and protected save directories), local ZIP/DLL/dylib/SO review and import, optimistic profile mod toggles, filter/sort controls, confirmed Update/Update All previews, and profile-scoped JSON, `waypoint.config.json` v1, and `.cfg`/`.ini` configuration editing.
- **Native shells & localization:** English localization resources across macOS SwiftPM `.lproj`, Windows WinUI `.resw`, and Linux GNU gettext catalogs; authoritative OS Light/Dark/System appearance sync; keyboard shortcuts; activity log; package-store recovery; redacted diagnostics; and app-update checking/staging (including 40-character nightly tags). Canonical icons live in `assets/icons/`.

**Incomplete / unavailable:**

- **Game adapters & runtime verification:** discovery records observations only; no concrete game adapter or runtime-verified support cell exists in `support/compatibility.json` (`cells` remains `[]`, strictly fail-closed). While private package storage and optional user-confirmed transactional game-folder deployment & vanilla restore (with Thunderstore/BepInEx/MelonLoader layout normalization) are implemented, verified modded launch and the in-game menu remain unavailable.
- **Catalog & app self-update:** the included official catalog currently publishes no packages; automatic app replacement and rollback remain incomplete.
- **Release status:** GitHub Actions publishes unsigned nightly previews after platform build and integrity checks pass. Stable releases additionally require runtime-verified cells for every declared platform. Native shells still require hosted CI build and interactive runtime verification.

## Project information

- [First-release features](FEATURES.md)
- [Product scope](docs/product/first-release-scope.md)
- [Architecture](docs/architecture/overview.md)
- [Supported platform status](docs/reference/supported-platforms.md)
- [Release package formats and integrity checks](docs/release-packages.md)
- [Localization guide](docs/development/localization.md)
- [Documentation index](docs/README.md)
- [Development and contribution guide](CONTRIBUTING.md)
- [GitHub repository](https://github.com/user01816362/Waypoint)
