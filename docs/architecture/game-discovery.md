# Game installation discovery

**Status:** Implemented (read-only discovery, binary/runtime inspection, and launch-plan helpers in source; interactive per-OS runtime verification and game-identity adapters remain pending).

## Discovery model

Discovery records are provider observations, not verified games. The registry uses a provider-neutral source identifier and exposes a validated batch API for independent provider adapters. The built-in scan reads Steam library metadata, Windows Epic Games Launcher `.item` manifests, and optional local Heroic/Legendary installed-game metadata for Epic Games Store and GOG, plus manually selected folders. The Heroic formats are launcher-owned local files, not stable storefront APIs; unreadable, malformed, stale, or unsupported records are skipped and reported. Waypoint does not read account credentials or invoke launcher commands. A provider integration may record its product/build identifiers, reported name, canonical install path, and evidence provenance. Those fields do not establish game identity or compatibility. Canonical `game_id` is absent until a game identity adapter validates the installation and records adapter-match evidence. A manually selected folder remains unidentified until then.

The provider model accepts independent store and launcher adapters. The Heroic reader checks documented per-platform configuration roots and bounds metadata reads and entry counts. It reports only existing absolute install directories and never promotes provider metadata to game identity. The observed Epic and GOG file formats have no stable external schema version, so they remain explicitly optional and may stop matching after launcher updates. No native Epic or GOG launch route is inferred from discovery. Steam standard-launch handoff remains a provider-specific feature; other providers require their own verified launch route.

### Manual folder scanning

When a player selects a folder (`crates/discovery/src/folders.rs`), Waypoint runs a read-only breadth-first scan up to depth 2, bounded to 8,192 inspected entries and 256 installation candidates, without starting any process. It detects macOS `.app` bundles (requiring `Contents/Info.plist` and `Contents/MacOS`), Windows `.exe` files, and Unix ELF or Mach-O executables while skipping hidden entries and common helper prefixes (`unins`, `setup`, `install`, `crash`, `unitycrash`, `update`, `helper`, `redist`). If no candidate executable is found, the selected folder itself is registered as a manual observation.

### Optional Heroic library import

Waypoint reads the following local metadata only when present:

- Epic/Legendary: `installed.json` under Heroic's `legendaryConfig/legendary` directory or the user's Legendary config directory. The map key is retained as the provider product ID; `install_path` must be an absolute path to an existing non-symlink directory.
- GOG/gogdl: `installed.json` under Heroic's `gog_store` or `gogdlConfig/heroic_gogdl` directory. `appName` and either `install_path` or `instapp_path` are read as local provider metadata; the path must be absolute and point to an existing non-symlink directory.

Roots follow [Heroic's documented configuration locations](https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/wiki/Troubleshooting) for Windows, macOS, Linux native, and Linux Flatpak. The reader has bounded file size and entry count, ignores individual stale/malformed entries, and surfaces metadata-file warnings. These records are local launcher observations, not direct storefront account inventory. Filesystem sandbox permissions can limit which launcher roots Waypoint can inspect. Users can still add any install folder manually.

### Epic Games Launcher on Windows

Waypoint checks `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests` for [local .item files](https://dev.epicgames.com/documentation/en-us/unreal-engine/academic-installation-of-unreal-engine). It uses `AppName` and an existing absolute `InstallLocation` when available. These records can include applications. [Relocated launcher data and registry overrides](https://dev.epicgames.com/documentation/en-us/unreal-engine/multiple-launcher-unreal-engine-installs) can require manual folder selection.

## Registry and file ownership

The shared discovery crate stores selected installations only under Waypoint's private data directory in `games/installations.json` (schema version 4). Records include a stable ID derived from the provider source and canonical path, the path, provider metadata where available, selected state, identity evidence, optional `identity_adapter` provenance, and optional `launch_options`. Including the source keeps independent provider observations distinct when they report the same path. Removing a record removes only the Waypoint entry; it never deletes or edits game files.

The registry validates its schema, size, record IDs, absolute paths, evidence uniqueness, and selected ID. It writes through a bounded temporary file and atomic replacement. A missing or changed path is shown as unavailable; provider-reported metadata and a path selection are never silently treated as verified game identity.

## Read-only binary and runtime inspection

`inspect-game-runtime` (`crates/discovery/src/inspect.rs`) performs a bounded, read-only walk over a registered installation directory (at most 2,048 entries, depth 4, regular non-symlink directories and files only, reading at most 4,096 header bytes per candidate binary). It parses PE32/PE64, ELF32/ELF64, and Mach-O/Universal binary headers to report executable format, CPU architectures, and primary executable, and checks for descriptive engine, runtime, loader, and execution-environment markers:

- **Engines and runtimes:** Unity Mono, Unity IL2CPP, Godot (`.pck`), and Unreal Engine.
- **Installed loaders:** BepInEx, MelonLoader, Unity Doorstop, GDWeave, and Lovely.
- **Execution environment:** `native`, `steam-proton` (Windows PE executable with a matching Steam `compatdata/<app_id>/pfx` directory on Linux), `macos-rosetta`, `windows-emulation`, `incompatible-arch`, or `unknown`.

Inspection output is descriptive observation only. It never establishes verified game identity, never modifies game files, and never unlocks modded launch (`support/compatibility.json` remains `cells: []`).

## Custom launch options and Proton helper

`set-installation-launch-options` and `get-launch-plan` (`crates/discovery/src/launch.rs`) store and preview validated per-installation launch arguments and Proton/Wine DLL overrides without invoking a shell:

- **Argument validation:** caps custom arguments at 2,048 bytes and 64 tokens, rejects control characters and unquoted shell metacharacters (`;`, `|`, `&`, `<`, `>`, `` ` ``, `$`, `(`, `)`) as well as `` ` `` and `$` inside quotes, and separates leading `KEY=VALUE` environment variables, optional wrapper commands before a single `%command%`, and trailing game arguments.
- **Proton/Wine DLL override helper:** validates and normalizes proxy DLL names (stripping optional `.dll`, max 64 bytes, safe ASCII identifiers), suggests `winhttp` for detected BepInEx or Unity Doorstop loaders and `version` for detected Lovely or MelonLoader loaders when Proton/Wine is observed, and merges `WINEDLLOVERRIDES=<dll>=n,b` into the previewed environment.
- **Live Steam preview:** formats a copyable `steam_launch_options_preview` string (`ENV=... wrapper %command% args`) that desktop shells display for 1-click copy.

## Launch boundary

The current Standard launch action supports:

- **Steam URI handoff:** available for one present, recorded Steam installation with an unambiguous Steam route. It sends `steam://rungameid/<id>` through the operating system URI handler. Manual installs and ambiguous duplicate Steam installs do not receive the Steam launch action.
- **macOS local `.app` launch:** on macOS, the shell can also open a present local `.app` bundle via `NSWorkspace` and observe `NSWorkspace` launch/termination notifications for running-state display.

Neither route attaches to the game process, verifies runtime loading, or claims payload readiness. A successful Steam handoff is recorded as an activity event with this limitation. Modded launch remains disabled for every installation until an exact game/build × OS × CPU × runtime × loader/payload × launch route has runtime verification in `support/compatibility.json` (`cells: []`).

## Current limits

- Steam, Windows Epic Games Launcher manifests, optional Heroic/Legendary metadata for Epic and GOG, and manual folder scanning are discovery sources; native Epic/GOG inventory and launch APIs, Lutris, and other sources are not implemented.
- Game-specific identity adapters, alternate store launch routes, runtime-verified Proton/Wine modded launch adapters, and verified build identification are not yet implemented.
- Folder selection, Steam metadata, and read-only binary inspection are discovery observations, not support evidence.
- The currently declared compatibility manifest contains zero runtime-verified game combinations (`cells: []`).
