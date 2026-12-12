# Game installation discovery

**Status:** source implementation in progress; hosted build and per-OS runtime checks are pending.

## Discovery model

Discovery records are provider observations, not verified games. The registry uses a provider-neutral source identifier and exposes a validated batch API for independent provider adapters. The built-in scan reads Steam library metadata and optional local Heroic/Legendary installed-game metadata for Epic Games Store and GOG, plus manually selected folders. The Heroic formats are launcher-owned local files, not stable storefront APIs; unreadable, malformed, stale, or unsupported records are skipped and reported. Waypoint does not read account credentials or invoke launcher commands. A provider integration may record its product/build identifiers, reported name, canonical install path, and evidence provenance. Those fields do not establish game identity or compatibility. Canonical `game_id` is absent until a game identity adapter validates the installation and records adapter-match evidence. A manually selected folder remains unidentified until then.

The provider model accepts independent store and launcher adapters. The Heroic reader checks documented per-platform configuration roots and bounds metadata reads and entry counts. It reports only existing absolute install directories and never promotes provider metadata to game identity. The observed Epic and GOG file formats have no stable external schema version, so they remain explicitly optional and may stop matching after launcher updates. No native Epic or GOG launch route is inferred from discovery. Steam standard-launch handoff remains a provider-specific feature; other providers require their own verified launch route.

### Optional Heroic library import

Waypoint reads the following local metadata only when present:

- Epic/Legendary: `installed.json` under Heroic's `legendaryConfig/legendary` directory or the user's Legendary config directory. The map key is retained as the provider product ID; `install_path` must be an absolute path to an existing non-symlink directory.
- GOG/gogdl: `installed.json` under Heroic's `gog_store` directory. `appName` and either `install_path` or `instapp_path` are read as local provider metadata; the path must be absolute and point to an existing non-symlink directory.

Roots follow [Heroic's documented configuration locations](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/wiki/Troubleshooting) for Windows, macOS, Linux native, and Linux Flatpak. The reader has bounded file size and entry count, ignores individual stale/malformed entries, and surfaces metadata-file warnings. These records are local launcher observations, not direct storefront account inventory. Filesystem sandbox permissions can limit which launcher roots Waypoint can inspect. Users can still add any install folder manually.

### Epic Games Launcher on Windows

Waypoint checks `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests` for [local .item files](https://dev.epicgames.com/documentation/en-us/unreal-engine/academic-installation-of-unreal-engine). It uses `AppName` and an existing absolute `InstallLocation` when available. These records can include applications. [Relocated launcher data and registry overrides](https://dev.epicgames.com/documentation/en-us/unreal-engine/multiple-launcher-unreal-engine-installs) can require manual folder selection.

## Registry and file ownership

The shared discovery crate stores selected installations only under Waypoint's private data directory in `games/installations.json`. Records include a stable ID derived from the provider source and canonical path, the path, provider metadata where available, selected state, and identity evidence. Including the source keeps independent provider observations distinct when they report the same path. Removing a record removes only the Waypoint entry; it never deletes or edits game files.

The registry validates its schema, size, record IDs, absolute paths, evidence uniqueness, and selected ID. It writes through a bounded temporary file and atomic replacement. A missing or changed path is shown as unavailable; provider-reported metadata and a path selection are never silently treated as verified game identity.

## Launch boundary

The current Standard launch action is available only for one present, recorded Steam installation with an unambiguous Steam route. It sends an OS URI handoff to Steam. Waypoint does not attach to the process or claim the game started, and it does not report payload readiness. A successful handoff is recorded as an activity event with this limitation.

Manual installs and ambiguous duplicate Steam installs do not receive the Steam launch action. Modded launch remains disabled for every installation until an exact game/build × OS × CPU × runtime × loader/payload × launch route has runtime verification in the compatibility manifest.

## Current limits

- Steam, Windows Epic Games Launcher manifests and optional Heroic/Legendary metadata for Epic and GOG are discovery sources; native Epic/GOG inventory and launch APIs, Lutris, and other sources are not implemented.
- Game-specific identity adapters, alternate store launch routes, Proton/Wine execution details, and verified build identification are not yet implemented.
- Folder selection and Steam metadata are discovery evidence, not support evidence.
- The currently declared compatibility manifest contains zero runtime-verified game combinations.
