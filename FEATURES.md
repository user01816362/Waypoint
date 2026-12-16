# First-release features

**Status:** Proposed product requirements. Every included feature below is intended for the first release; there is no deferred-feature roadmap in this file. A feature that depends on a loader must be enabled only for adapter capabilities verified for that exact support cell.

The user-facing desktop UI labels isolated mod setups as **Presets**; storage schemas, Rust types, and the versioned manager ABI persist them as `profile`. The detailed boundaries and the Rust-only integration release gate are in [the first-release scope](docs/product/first-release-scope.md). Product decisions belong there and in accepted ADRs; this file is the user-visible feature checklist.

## Game library and compatibility

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F01 | Supported-game registry | Record game/build, OS, CPU, runtime, loader/payload, native/Proton/Wine execution environment and process namespace, launch route, graphics/input path, verification date, and limitations for every supported combination. |
| WP-F02 | Smart discovery and runtime inspection | Read known launcher metadata (Steam, Windows Epic Games Launcher, optional Heroic) and known install locations; provide manual path selection; validate game identity using visible evidence. Offer read-only runtime inspection (executable format, architecture, engine, execution environment, detected loaders) and per-installation custom launch options with a live Steam Launch Options preview. Show identity detection separately from runtime/loader support. Discovery and inspection never modify files. |
| WP-F03 | Compatibility status | Show `source-reviewed`, `build-verified`, `runtime-verified`, or `unsupported`. Only runtime-verified combinations can use Modded launch. |
| WP-F04 | Multiple installations | Save and switch among verified installations and their presets. Unknown or conflicting evidence stops the modded path. |

## Mods, catalogs, and presets

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F05 | Catalog search | Browse/search approved catalogs; show mod ID, author, source, versions, supported game/runtime, dependencies, conflicts, description/readme, and release notes when provided. Cache metadata for offline display. |
| WP-F06 | Local package import | Accept only documented local formats (`.zip`, `.dll`, `.dylib`, `.so`) via file picker or drag-and-drop; preview identity, files, source, and compatibility before adding a disabled private copy to the preset. |
| WP-F07 | Dependency-aware mod lifecycle | Install, enable, disable, update one/all, pin or ignore versions, and uninstall. Provide dependency cascade previews, atomic bulk Enable/Disable/Remove actions, and a Preset Health Doctor (reporting missing/disabled dependencies, file conflicts, and available updates with 1-click dependency fixes) before applying changes. |
| WP-F08 | Installation-scoped presets | Search presets by name; create, select, clone, rename, export, import, restore, and delete presets. Scope presets to the selected installation or keep them explicitly unassigned. Show scope on each preset and confirm assign/move operations. Legacy global profiles migrate to Unassigned. Preview imports and resolve duplicate/conflicting IDs before applying. Keep enabled mods, versions, config, and load order isolated; never modify game saves. |
| WP-F09 | Load order | Allow editing the preset's stored load order while enforcing recorded dependency ordering, and explain dependency order and SHA-256 file-conflict winners. Stored order is applied during optional user-confirmed transactional deployment and whenever a verified adapter enforces load order. |
| WP-F10 | Configuration editor | Offer lossless `.cfg`/`.ini` typed form editing with raw-text fallback, typed controls for `waypoint.config.json` v1 schemas and JSON fields, live game-folder config discovery with optional **Sync to Game Folder** and **Open Config Folder**, 3-way unsaved-change guards (file switch, tab switch, window close), restore defaults, and preset-scoped overrides. |
| WP-F11 | Preset sharing and sync | Export/import versioned preset JSON archives, offline `waypoint-profile:v1:` share codes, and portable ZIP bundles containing selected local packages. Support an optional user-selected sync folder with revision tracking and conflict copies; never silently replace a newer preset. No account is required. |
| WP-F12 | Custom catalogs | Allow explicit user-added catalog sources (including curated community catalog presets and custom HTTPS indexes) with visible provenance and trust state. Catalog-provided code is never treated as trusted solely because it is listed. |

## Launch, runtime, and in-game menu

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F13 | Standard launch | Launch through the normal game route with Waypoint's payload disabled or restored; show the resulting state. |
| WP-F14 | Modded launch | Launch the selected supported adapter and active preset. Do not report success until the expected payload confirms readiness. |
| WP-F15 | Loader and payload management | Detect, install, update, repair, disable, and remove only adapter-declared files; verify versions/hashes and keep rollback data. |
| WP-F16 | Game-specific menu | For each supported game's verified adapter, provide a toggleable Rust menu with configurable hotkey, categories, keyboard navigation, visible settings state, per-preset values, safe defaults, and clean exit. |
| WP-F17 | Runtime lifecycle | Track load, ready, error, shutdown, and process exit separately. Do not promise hot-unload unless that payload has a verified shutdown contract. |

## Recovery, updates, and usability

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F18 | Safe installs, deployment, and recovery | Validate paths, archive entries, file sizes, hashes, and package ownership. Stage changes, support optional user-confirmed transactional game-folder deployment with SHA-256 verification, vanilla backups, vanilla restore, crash-interrupted deployment recovery, and protected save directories; recover interrupted transactions, roll back failures, and allow safe pruning of unreferenced private package storage. |
| WP-F19 | Offline mode | Manage local presets and cached catalogs/packages when offline; label remote status as stale and never imply it is current. |
| WP-F20 | Recovery mode | Surface pending package-store and deployment recovery automatically via a global recovery banner and **Settings → Diagnostics & Recovery**; support inspecting incomplete operations, restoring known-good files, verifying and recovering staged app updates offline against integrity receipts, disabling the modded route, and opening diagnostics. Preview changes and confirm destructive restoration. |
| WP-F21 | Update status | Separate stable/nightly Waypoint app updates from catalog, loader, payload, and mod updates. Verify package SHA-256; show the release source and available build-provenance link. Label packages unsigned and do not claim publisher verification. Show source/version/release notes/progress/result/restart requirement; allow defer/retry; recover or roll back failed app updates without changing game-support status. |
| WP-F22 | Diagnostics | Show timestamped operation states, stable error codes, manager/loader logs when available, and a previewable redacted support bundle. Telemetry is not required. |
| WP-F23 | Onboarding | Use direct Library and Preset selection as the primary entry flow while preserving onboarding state (`welcome`, installation selection, compatibility review, preset setup, review, ready) in storage so guided setup can be skipped, closed, resumed, or reset without deleting presets. |
| WP-F24 | Accessibility and localization readiness | Keyboard operation, visible focus, accessible names/roles, large text/high contrast support, state not communicated by color alone, externalized strings, text expansion, and RTL-ready layout. Follow OS text scaling, contrast, and reduced-motion preferences. Verify launcher and overlay separately. |
| WP-F25 | Appearance and navigation | Game-scoped navigation (Library, active game's Mods/Presets/Configuration, and Settings), header **Downloads** popover for active transfers, System/Light/Dark theme, OS-managed text scaling, searchable lists, configurable section shortcuts with conflict checks (`open-activity` opens **Settings → Diagnostics & Recovery**), and visible shortcut hints persisted and dispatched through each native keyboard system. |
| WP-F26 | Native desktop controls | Use WinUI 3/C++/WinRT on Windows, SwiftUI/AppKit on macOS, and GTK 4 on Linux. Keep OS shells isolated; Windows/macOS use the versioned Rust C ABI, while the Rust GTK shell uses the shared in-process command client. Production builds omit web, webview, TUI, HTML, and browser features. |
| WP-F27 | Distribution and app updates | Publish per-OS packages from matching hosted runners with checksums and build provenance. Keep packages unsigned and not notarized under the current release policy; state that limitation clearly. Show stable channel by default with explicit nightly opt-in; preserve presets and recover interrupted app updates. |

## Release exclusions

These are product boundaries, not promised later features:

- Generic live injection into arbitrary processes or a claim to support every game-engine title.
- General-purpose runtime instrumentation in the player-facing app.
- Anti-cheat, DRM, code-signing, SIP, protected-process, permission, or security-control bypass.
- Stealth/undetected modes, manual-map or thread-hijack fallback, or automatic privilege elevation.
- C# project code or HTML/WebView UI.
- Silent downloads/installations, arbitrary package scripts executed by the manager, remote code execution, or telemetry by default.
- Hosted account/cloud service, social feed, marketplace upload hosting, chat, save editing, or unsupported game/runtime adapters.

The manager may install third-party mods written in other languages only where a verified adapter supports them. This does not make those packages Rust or make their runtime path supported by default.
