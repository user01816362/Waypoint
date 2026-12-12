# First-release features

**Status:** proposed product requirements. Every included feature below is intended for the first release; there is no deferred-feature roadmap in this file. A feature that depends on a loader must be enabled only for adapter capabilities verified for that exact support cell.

The detailed boundaries and the Rust-only integration release gate are in [the first-release scope](docs/product/first-release-scope.md). Product decisions belong there and in accepted ADRs; this file is the user-visible feature checklist.

## Game library and compatibility

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F01 | Supported-game registry | Record game/build, OS, CPU, runtime, loader/payload, native/Proton/Wine execution environment and process namespace, launch route, graphics/input path, verification date, and limitations for every supported combination. |
| WP-F02 | Smart discovery | Read known launcher metadata and known install locations; provide manual path selection; validate game identity using visible evidence. Show identity detection separately from runtime/loader support. Discovery never modifies files. |
| WP-F03 | Compatibility status | Show `source-reviewed`, `build-verified`, `runtime-verified`, or `unsupported`. Only runtime-verified combinations can use Modded launch. |
| WP-F04 | Multiple installations | Save and switch among verified installations and their profiles. Unknown or conflicting evidence stops the modded path. |

## Mods, catalogs, and profiles

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F05 | Catalog search | Browse/search approved catalogs; show mod ID, author, source, versions, supported game/runtime, dependencies, conflicts, description/readme, and release notes when provided. Cache metadata for offline display. |
| WP-F06 | Local package import | Accept only documented archive formats; preview identity, files, source, and compatibility before install. |
| WP-F07 | Dependency-aware mod lifecycle | Install, enable, disable, update one/all, pin or ignore versions, and uninstall. Resolve dependencies and report conflicts before applying. |
| WP-F08 | Installation-scoped profiles | Search profiles by name; create, select, clone, rename, export, import, restore, and delete profiles. Scope profiles to the selected installation or keep them explicitly unassigned. Show scope on each profile and confirm assign/move operations. Legacy global profiles migrate to Unassigned. Preview imports and resolve duplicate/conflicting profile IDs before applying. Keep enabled mods, versions, config, and load order isolated; never modify game saves. |
| WP-F09 | Load order | Show and edit order only when the selected adapter can enforce it; explain dependency ordering and file conflicts. |
| WP-F10 | Configuration editor | Offer typed controls for supported schemas, text-editor fallback, unsaved-change prompts, restore defaults, and profile-scoped config. |
| WP-F11 | Profile sharing and sync | Export/import a versioned profile archive. Support an optional user-selected sync folder with revision tracking and conflict copies; never silently replace a newer profile. No account is required. |
| WP-F12 | Custom catalogs | Allow explicit user-added catalog sources with visible provenance and trust state. Catalog-provided code is never treated as trusted solely because it is listed. |

## Launch, runtime, and in-game menu

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F13 | Standard launch | Launch through the normal game route with Waypoint's payload disabled or restored; show the resulting state. |
| WP-F14 | Modded launch | Launch the selected supported adapter and active profile. Do not report success until the expected payload confirms readiness. |
| WP-F15 | Loader and payload management | Detect, install, update, repair, disable, and remove only adapter-declared files; verify versions/hashes and keep rollback data. |
| WP-F16 | Game-specific menu | For each supported game's verified adapter, provide a toggleable Rust menu with configurable hotkey, categories, keyboard navigation, visible settings state, per-profile values, safe defaults, and clean exit. |
| WP-F17 | Runtime lifecycle | Track load, ready, error, shutdown, and process exit separately. Do not promise hot-unload unless that payload has a verified shutdown contract. |

## Recovery, updates, and usability

| ID | Feature | First-release acceptance |
|---|---|---|
| WP-F18 | Safe installs and recovery | Validate paths, archive entries, file sizes, hashes, and package ownership. Stage changes, back up affected files, commit after validation, recover interrupted transactions, and roll back failures. |
| WP-F19 | Offline mode | Manage local profiles and cached catalogs/packages when offline; label remote status as stale and never imply it is current. |
| WP-F20 | Recovery mode | Inspect incomplete operations, restore known-good files, disable the modded route, and open diagnostics. Preview changes and confirm destructive restoration. |
| WP-F21 | Update status | Separate stable/nightly Waypoint app updates from catalog, loader, payload, and mod updates. Verify package SHA-256; show the release source and available build-provenance link. Label packages unsigned and do not claim publisher verification. Show source/version/release notes/progress/result/restart requirement; allow defer/retry; recover or roll back failed app updates without changing game-support status. |
| WP-F22 | Diagnostics | Show timestamped operation states, stable error codes, manager/loader logs when available, and a previewable redacted support bundle. Telemetry is not required. |
| WP-F23 | Onboarding | Offer welcome, installation selection, separate compatibility review, profile setup, package review, and manager-ready state. Skip, close, resume, and reset without deleting profiles. |
| WP-F24 | Accessibility and localization readiness | Keyboard operation, visible focus, accessible names/roles, large text/high contrast support, state not communicated by color alone, externalized strings, text expansion, and RTL-ready layout. Follow OS text scaling, contrast, and reduced-motion preferences. Verify launcher and overlay separately. |
| WP-F25 | Appearance and navigation | System/light/dark theme, OS-managed text scaling, searchable lists, configurable section shortcuts with conflict checks, and visible shortcut hints. Shortcut edits are persisted and dispatched through each desktop shell's native keyboard system. |
| WP-F26 | Native desktop controls | Use WinUI 3/C++/WinRT on Windows, SwiftUI/AppKit on macOS, and GTK 4 on Linux. Keep OS shells isolated; Windows/macOS use the versioned Rust C ABI, while the Rust GTK shell uses the shared in-process command client. Production builds omit web, webview, TUI, HTML, and browser features. |
| WP-F27 | Distribution and app updates | Publish per-OS packages from matching hosted runners with checksums and build provenance. Keep packages unsigned and not notarized under the current release policy; state that limitation clearly. Show stable channel by default with explicit nightly opt-in; preserve profiles and recover interrupted app updates. |

## Release exclusions

These are product boundaries, not promised later features:

- Generic live injection into arbitrary processes or a claim to support every Unity/game-engine title.
- General-purpose runtime instrumentation in the player-facing app.
- Anti-cheat, DRM, code-signing, SIP, protected-process, permission, or security-control bypass.
- Stealth/undetected modes, manual-map or thread-hijack fallback, or automatic privilege elevation.
- C# project code or HTML/WebView UI.
- Silent downloads/installations, arbitrary package scripts executed by the manager, remote code execution, or telemetry by default.
- Hosted account/cloud service, social feed, marketplace upload hosting, chat, save editing, or unsupported game/runtime adapters.

The manager may install third-party mods written in other languages only where a verified adapter supports them. This does not make those packages Rust or make their runtime path supported by default.
