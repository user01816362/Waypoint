# Library, modes, and launch routes

Use **Library** as the primary entry point to discover installations, inspect runtime evidence, configure launch options, and switch into game-scoped mod and preset management. See [Using Waypoint](user-guide/README.md) for step-by-step workflows and [supported platforms](reference/supported-platforms.md) for current platform baselines.

## Library and workspace navigation

1. Run **Discover installed games** to read available Steam, Windows Epic Games Launcher, and optional Heroic (Epic/GOG) metadata, or choose **Choose Game Folder…** to add a local app, game folder, or parent folder containing several games. Discovery is read-only and never modifies game files.
2. Open **Installation Details** on any game card to view its location, source, identity evidence, compatibility state, and read-only **Runtime Inspection** (executable format, architecture, engine, execution environment such as native, Proton, Rosetta, or emulation, and any detected loader files).
3. Choose **Manage Mods** to select that installation and open its active preset (stored internally as a profile). If the installation has no presets yet, Waypoint creates `Default` on first use.
4. Use the sidebar to move between **Library**, the active game's **Mods**, **Presets**, and **Configuration** views, and **Settings**. Use the preset picker in the workspace header or **Presets** to switch or create isolated setups; switches in **Installed Mods** change the active preset only. Existing onboarding history is preserved in storage while direct Library and Preset selection serves as the primary flow.

## Import a local mod

Choose or drop one `.zip`, `.dll`, `.dylib`, or `.so` file in **Mods**. Check the active preset, file list, SHA-256, and version before confirming. If you switch games, change presets, or edit the preset during review, review the file again before importing.

Waypoint stores a private copy that starts disabled and does not touch game files until you enable it and explicitly confirm **Deploy Preset…**. Importing a library does not load it into a game, and file deployment remains separate from verified modded launch. Only use mods from sources you trust.

The review suggests an editable package ID from a single manifest or the filename. A ZIP can supply a version through `version_number` or `version` in `manifest.json`. Conflicting versions, ambiguous manifests and loose libraries leave the version blank. Manifest details are supplied by the package author. The dependency preview lists up to eight entries and does not install dependencies or link a local file to a catalog.

## Play and launch options

Choose **Play** (or **Play via Steam**) for a standard launch handoff. For a local macOS `.app` bundle, Waypoint shows **Starting…** while opening the app and **Running** while that process stays open. A storefront accepting a launch request does not confirm that the game started.

Open **Launch Options…** from a game's actions menu to save validated per-installation custom arguments (including environment variables and wrapper commands before `%command%`), configure an optional Proton/Wine proxy DLL override (with automatic suggestions when applicable), and copy the live **Steam Launch Options Preview**.

Modded play and the in-game menu remain unavailable without a runtime-verified game integration in `support/compatibility.json`.

## Offline and recovery modes

- **Offline mode:** local presets, local imports, cached catalog search, share codes, portable ZIP bundles, and staged app-update verification continue working without network access. Cached catalog metadata is labeled with its freshness state and never implies live freshness.
- **Active transfers:** open the **Downloads** popover in the workspace header to monitor active catalog or app-update transfers and cancel downloads in progress.
- **Recovery and diagnostics:** pending package-store operations or interrupted game-folder deployments automatically surface in the **global recovery banner** at the top of the window. Open **Settings → Diagnostics & Recovery** to review and resolve pending recovery items, inspect recent activity, or preview and save a redacted support bundle. **Clear Recent Activity** hides earlier entries across restarts while keeping diagnostic records available for support.
