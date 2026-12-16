# macOS shell

This directory owns the Waypoint desktop shell implemented with SwiftUI and AppKit integration where needed. It contains macOS presentation and OS integration only. It calls shared Rust use cases through the versioned C ABI v6 declared in [`../include/waypoint_core.h`](../include/waypoint_core.h); product behavior and game payload behavior remain in Rust.

## Platform baseline and build rules

Build with Xcode 27 and the macOS 27 SDK on the GitHub-hosted `xcode-27` runner using [`../Package.swift`](../Package.swift) (Swift `6.4`, `.macOS(.v27)`). Waypoint requires macOS 27 and uses SwiftUI's official [`glass`](https://developer.apple.com/documentation/swiftui/primitivebuttonstyle/glass) and [`glassProminent`](https://developer.apple.com/documentation/swiftui/primitivebuttonstyle/glassprominent) styles for selected navigation and primary actions, with system Liquid Glass navigation. Keep Liquid Glass in the controls and navigation layer and use normal native content surfaces for page content, following Apple's [materials guidance](https://developer.apple.com/design/human-interface-guidelines/materials). Do not add older-OS `#available` or `@available` branches. Use `NavigationSplitView` for multi-column navigation. Treating Swift deprecation diagnostics as errors in Waypoint-owned code is a project policy rule; `platform/Package.swift` does not yet pass `-warnings-as-errors`.

See [release packages](../../docs/release-packages.md) and [macOS packaging](../../packaging/macos/README.md) for unsigned bundle metadata, local ad-hoc arm64 Mach-O signing, DMG/ZIP packaging, and Gatekeeper guidance.

The manager must not weaken Hardened Runtime or SIP, and must not request an entitlement as an injection workaround. Local builds are not used; GitHub Actions (`swift build` and `swift test --package-path platform`) is the macOS build and test environment.

## Source layout

```text
platform/
├── Package.swift                                  # SwiftPM executable & WaypointTests target
└── macos/
    ├── Sources/Waypoint/
    │   ├── App.swift                              # Primary Window, commands, AppKit close/quit guards
    │   ├── Bridge/                                # C ABI v6 client shims
    │   ├── Navigation/                            # ShellModel, split view, header switcher, banners
    │   ├── Library/                               # Game cards, discovery, launch options, info popover
    │   ├── Profiles/                              # Presets list, scope, share codes, bundles, history, sync
    │   ├── Mods/                                  # ModsScreen, deploy/verify/restore, health doctor, inspector
    │   ├── Catalogs/                              # Browse, search, install plans, sources, downloads popover
    │   ├── Configuration/                         # Lossless .cfg/.ini forms, raw text, JSON editor, guards
    │   ├── Settings/                              # General, Updates, Shortcuts, storage cleanup, staged updates
    │   ├── Activity/                              # Diagnostics & Recovery, activity timeline, support bundle
    │   └── Resources/en.lproj/Localizable.strings # CI-verified English localization table
    └── Tests/                                     # Hosted navigation smoke tests (swift test)
```

## Implemented shell behavior

- **Game-scoped workspace and window lifecycle:** one primary SwiftUI `Window` with `NavigationSplitView` (`Library`, active-game `Mods` / `Presets` / `Configuration`, and `Settings` with folded `Diagnostics & Recovery`), header workspace switcher, toolbar Downloads popover, and an auto-surfacing Global Recovery banner. `WaypointAppDelegate` terminates the app when the last window closes, and `WindowCloseDelegateProxy` plus `WaypointAppDelegate.applicationShouldTerminate(_:)` enforce 3-way Save/Discard/Cancel unsaved-configuration prompts across `.cfg`/`.ini` and JSON edits alongside in-app navigation guards.
- **Mods, deployment, and inspectors:** native drag-and-drop archive import and load-order reordering, optimistic non-flickering mod toggles with dependency cascade previews, a trailing `.inspector(...)` detail pane with collapsed Technical Details, Preset Health Doctor with one-click fixes, and optional user-confirmed transactional game-folder deployment, verification, vanilla restore, and interrupted-deployment recovery (`ModsScreen.swift`).
- **Presets, configuration, and maintenance:** offline `waypoint-profile:v1:` share codes, portable preset bundles, revision history and folder sync, private package-store cleanup, staged app-update recovery, and live `NSApplication.shared.appearance` synchronization across System, Light, and Dark modes. All blocking FFI calls run off `@MainActor`.
- **Localization:** CI verifies 100% coverage of all **29** `manager.error.<code>` keys and **91** `activity.event.<code>` keys in `Localizable.strings` (see the [localization guide](../../docs/development/localization.md)).

## Current status boundary

See the [root README](../../README.md#development-status) for the canonical cross-platform implementation status. Optional user-confirmed transactional game-folder deployment, verification, vanilla restore, and recovery are implemented in source; no game adapter is runtime-verified yet, so verified modded launch and the in-game menu remain unavailable.
