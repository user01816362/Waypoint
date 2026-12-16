# Waypoint

Waypoint is a cross-platform game mod manager in development. It helps players discover game installations, organize isolated mod setups (**Presets**, stored internally as profiles), manage packages and configuration, and launch games with a clear view of compatibility and recovery status.

## Product

- **Game library:** detect game installations, inspect runtime metadata read-only, and organize multiple installations.
- **Presets:** create, duplicate, switch, share, sync, import, and export isolated mod setups with their own settings and revision history.
- **Mods and catalogs:** browse curated community catalog presets and custom HTTPS catalogs, inspect versions and dependencies, work offline with cached metadata, and manage updates.
- **Safe changes:** review package contents, detect file conflicts, apply changes through recoverable transactions, and restore original files managed by Waypoint.
- **Launch and recovery:** launch games normally with validated launch options, work offline, and recover interrupted package or deployment operations.
- **Diagnostics:** review operation history in Settings and prepare a redacted support report.
- **Native desktop experience:** use native controls on Windows, macOS, and Linux, with keyboard shortcuts and OS accessibility support.
- **Game menu:** provide a separate in-game menu for each game integration that has been runtime-verified.

## Development status

Waypoint is in active development. This section is the canonical summary of what is implemented in source versus what remains incomplete.

**Implemented in source (shared Rust core at `ABI_VERSION = 6` + macOS, Windows, and Linux native shells):**

- **Workspace, library & launch options:** game-scoped navigation (**Library** → active game [**Mods**, **Presets**, **Configuration**] → **Settings** with **Diagnostics & Recovery**, header **Downloads** popover, and global recovery banner); Steam, Windows Epic Games Launcher `.item` manifests, optional Heroic (Epic/GOG) metadata, and local game/collection folder scanning; read-only runtime binary, engine, architecture, execution environment (native/Proton/Rosetta/emulation), and loader inspection; custom launch options with a Proton/Wine DLL override helper and live Steam Launch Options preview; and 1-click Play (Steam handoff & macOS local `.app` launch).
- **Presets & portability:** installation-scoped presets (persisted as `profile` in storage and the manager ABI), revision history and restore, offline `waypoint-profile:v1:` share codes, JSON archives, portable ZIP bundles with selected local packages, lock-guarded folder sync with conflict resolution, and OneDrive/FAT32/exFAT/SMB-safe atomic file I/O.
- **Mods, catalogs, deployment & configuration:** curated community catalog presets and custom HTTPS catalogs with `PublicDnsResolver` SSRF protection and host-family redirect caps; cached offline search; SemVer dependency resolution and confirmed Update/Update All previews; Preset Health Doctor (with 1-click enable-dependencies); SHA-256 file-conflict detection; optimistic mod toggles, dependency cascade previews, and atomic bulk Enable/Disable/Remove; native drag-and-drop load-order reordering and local `.zip`/`.dll`/`.dylib`/`.so` drag-and-drop or file-picker import; optional user-confirmed transactional game-folder deployment, SHA-256 verification, vanilla restore, and crash-interrupted deployment recovery with automatic mod-archive layout normalization and protected save directories; unused package storage pruning; and lossless `.cfg`/`.ini` typed config editing (with live game-folder sync, **Open Config Folder**, and 3-way unsaved-change guards) alongside JSON and `waypoint.config.json` v1 editors.
- **Native shells, diagnostics & updates:** English localization resources across macOS SwiftPM `.lproj`, Windows WinUI `.resw`, and Linux GNU gettext catalogs with CI-verified coverage for all 91 activity codes (including 103 verified Windows `Resources.resw` keys) and 29 manager error codes; authoritative OS Light/Dark/System appearance sync; configurable navigation shortcuts; redacted support-bundle preview/export; package-store recovery; and GitHub Releases update checks, SHA-256 staging (including 40-character nightly tags), and offline receipt-verified staged-update recovery UI. Canonical icons live in `assets/icons/`.

**Incomplete / unavailable:**

- **Game adapters & runtime verification:** discovery and runtime inspection record observations only; no concrete game adapter or runtime-verified support cell exists in `support/compatibility.json` (`cells` remains `[]`, strictly fail-closed). While private package storage and optional user-confirmed transactional game-folder deployment and vanilla restore (with automatic mod-archive layout normalization and protected save directories) are implemented, verified modded launch, loader orchestration, and the in-game menu remain unavailable.
- **Catalog & app self-update:** the included official catalog (`support/catalog.json`) currently publishes `"packages": []`; automatic app installation and rollback remain incomplete.
- **Release status:** GitHub Actions publishes unsigned, unnotarized nightly previews (macOS uses local ad-hoc signing only for arm64 execution) after platform build and integrity checks pass. Stable releases additionally require runtime-verified cells for every declared platform. Native shells still require hosted CI build and interactive runtime verification.

## Project information

- [User guide](docs/user-guide/README.md)
- [First-release features](FEATURES.md)
- [Product scope](docs/product/first-release-scope.md)
- [Architecture](docs/architecture/overview.md)
- [Supported platform status](docs/reference/supported-platforms.md)
- [Release package formats and integrity checks](docs/release-packages.md)
- [Localization guide](docs/development/localization.md)
- [Documentation index](docs/README.md)
- [Changelog](CHANGELOG.md)
- [Security policy](SECURITY.md)
- [Development and contribution guide](CONTRIBUTING.md)
- [GitHub repository](https://github.com/user01816362/Waypoint)
