# Waypoint

**Status:** early implementation. The compatibility manifest checker is implemented; the desktop manager and game integration are not.

Waypoint is planned as a cross-platform game mod manager with a shared Rust core, separate OS-native desktop shells, and a game-specific in-game menu. Windows uses WinUI 3/C++/WinRT, macOS uses SwiftUI/AppKit, and Linux uses GTK 4. The manager contains no HTML, WebView, Tauri, browser, or local UI server. The game menu is a distinct surface rendered through the supported game's graphics and input path.

## Product rules

- No C# authored or bundled as Waypoint code.
- No HTML, WebView, Tauri, or local web UI server in the desktop manager.
- Native desktop controls are a release requirement. Each OS shell is isolated under `platform/<os>` and calls shared Rust use cases through a versioned C ABI.
- No Frida in the player-facing release.
- No universal injector or unsupported-game fallback. Support is declared per game build, OS, CPU, runtime, and loader route.
- No anti-cheat/DRM bypass, stealth mode, or disabling OS protections.

The first game candidate is Hollow Knight: Silksong, based on the prior research. Its exact build and a Rust-only payload path remain unverified. The product must not claim support until the release gate in the [first-release scope](docs/product/first-release-scope.md) passes.

## Start here

GitHub repository: [user01816362/Waypoint](https://github.com/user01816362/Waypoint). Hosted checks and release gates are defined in [the build workflow](.github/workflows/build.yml).

- [Feature list](FEATURES.md): first-release features and acceptance conditions.
- [First-release scope](docs/product/first-release-scope.md): product boundaries, initial target assumptions, and exclusions.
- [Architecture](docs/architecture/overview.md): manager, Rust core, game adapter, and payload boundaries.
- [UI and UX](docs/architecture/ui-ux.md): launcher navigation, user journeys, native shell behavior, and overlay acceptance.
- [Loading and injection](docs/architecture/loading-and-injection.md): loader boundaries, evidence, and Rust-only runtime release gate.
- [App updates](docs/architecture/app-updates.md): stable/nightly channels, package integrity, and rollback behavior.
- [Operating modes and onboarding](docs/onboarding-and-modes.md): Vanilla, Modded, Offline, Recovery, and skip/resume setup.
- [Supported platform matrix](docs/reference/supported-platforms.md): intended platforms and verification state.
- [Documentation index](docs/README.md): specs, architecture, guides, and references.
- [Agent instructions](AGENTS.md): required context and contribution rules.

## Implementation state

The only implemented product code is the Rust compatibility crate in `crates/compatibility`, which parses and validates the support manifest and makes fail-closed exact-match support decisions. The workspace does not yet contain the desktop shells, manager workflows, app updater, game adapters, payload, in-game menu, or installable package scripts. The support matrix currently has no runtime-verified game cells, so no game is supported and Modded launch is unavailable. GitHub Actions provides hosted Rust checks and release gates; those gates do not mean the product is complete. See [CHANGELOG.md](CHANGELOG.md) for project state.
