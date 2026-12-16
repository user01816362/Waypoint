# System architecture

**Status:** Implemented (shared Rust manager core and native Windows, macOS, and Linux desktop shells in source; OS-level self-update installation/rollback, concrete game adapters, in-game menu, and runtime-verified support cells remain unimplemented; `support/compatibility.json` remains `cells: []` and release builds are unsigned).

Waypoint separates external manager workflows from game-process payloads. Implemented in source: profile and catalog workflows, dependency cascade previews and atomic bulk toggles, load-order reordering, SHA-256 file-conflict detection, profile health diagnostics, lossless `.cfg`/`.ini` and `waypoint.config.json` v1 typed editing, portable profile ZIPs and offline `waypoint-profile:v1:` share codes, storage cleanup (`list-unused-packages` / `prune-unused-packages`), offline staged-update recovery (`list-staged-updates` / `recover-staged-update`), read-only Steam/Epic/Heroic/folder discovery plus binary/runtime inspection, validated custom launch options and Proton `WINEDLLOVERRIDES` previews (`crates/discovery/src/launch.rs`), a crash-recoverable game-folder deployment and vanilla-restore engine, and standard Steam URI and macOS local `.app` launch handoffs. App update checks, SHA-256 staging, and offline receipt verification are implemented, while OS package installation, automatic replacement/rollback, and first-launch verification remain incomplete. See [README.md](../../README.md) for the single canonical development status summary.

## System boundaries

```mermaid
flowchart LR
    accTitle: Waypoint system boundaries
    accDescr: Native Windows, macOS, and Linux shells call the shared Rust manager core, which separates manager workflows from future runtime-verified game adapters and payloads.
    WIN["Windows WinUI 3 / C++ shell"] --> ABI["Versioned C ABI (desktop-ffi)"]
    MAC["macOS 27 SwiftUI / AppKit shell"] --> ABI
    LNX["Linux GTK 4 / libadwaita shell"] --> CORE["Shared Rust Manager Core"]
    ABI --> CORE
    CORE --> MODS["Discovery, Compatibility, Catalogs, Profiles, Packages"]
    CORE --> OPS["Settings, Updates, Redacted Diagnostics"]
    CORE -.->|"Verified Adapter Hand-off"| ADAPTER["Game Adapter (Tier 1 / Tier 2)"]
    ADAPTER -.-> PAYLOAD["Game-Specific Rust Payload & In-Game Menu"]
```

The manager is an external process. It owns discovery, package/catalog network access, profiles, settings, launch orchestration, recovery, and diagnostics. The game payload is a separately built artifact and only owns its game-specific lifecycle, supported game API access, and menu bridge. The adapter declares the route between them. No generic injector API may imply support beyond a verified adapter.

All three shells use the same versioned command contract and shared Rust use cases. Windows and macOS cross a versioned C ABI; the GTK shell uses a safe in-process Rust client. Keep UI view state and platform presentation outside domain, package, and runtime contracts. Keep catalog/download/archive code outside the game process.

## Native desktop UI

Use platform-native controls in each shell: WinUI 3 with C++/WinRT on Windows 11 26H2 (build 26300+) with Windows App SDK 2.7.2, SwiftUI with AppKit integration on macOS 27 (Swift 6.4), and GTK 4.24/libadwaita 1.10 on Ubuntu 26.10. Windows and macOS shells may contain C++/Swift UI glue; Waypoint-owned manager logic, game integration, and payload remain Rust. Build against the current stable SDKs selected for these explicit release baselines, and do not add older-OS availability fallbacks. See [supported platforms](../reference/supported-platforms.md).

Per-OS shells offer equivalent tasks and states while preserving platform navigation, dialogs, menus, keyboard conventions, accessibility, text input, packaging, and clear unsigned-package trust warnings.

## In-game menu

The menu is not an OS-native desktop window. It is drawn through the game's graphics path and routed through its input/lifecycle integration. Keep overlay state and rendering separate from launcher UI. No in-game menu or runtime-verified game integration is implemented yet. See [UI and UX](ui-ux.md) and [loading and injection](loading-and-injection.md).

## Core responsibilities

| Area | Owns |
|---|---|
| Domain and application | Game, installation, profile, and package types, onboarding/launch state machines, and user-action orchestration |
| Discovery | Shared Rust (`crates/discovery`) read-only Steam, Windows Epic Games Launcher, optional Heroic/Legendary/GOG, and manual folder scanning, binary/runtime inspection, and validated launch-option / Proton `WINEDLLOVERRIDES` plans |
| Compatibility | Evidence collection, compatibility records, fail-closed support status, and two-tier capability matching |
| Platform shell | Native UI presentation, canonical data paths, OS dialogs, keyboard/accessibility integration, standard launch handoffs, and OS integration |
| Catalogs and packages | Catalog clients (`waypoint-v1`, `thunderstore-v1`), metadata cache, SemVer dependency solver, safe archive validation, `.cfg`/`.ini` and `waypoint.config.json` v1 config editing, SHA-256 file-conflict detection, layout normalization, private-store ownership/cleanup, and transactional deployment/vanilla restore |
| Profiles | Per-profile enabled state, load order, and config overrides, revision history, JSON archives, offline `waypoint-profile:v1:` share codes, portable ZIP bundles, and lock-guarded folder sync with preserved conflict copies |
| Adapter registry | Exact game, runtime, loader, and payload declaration and supported operations |
| Payload | Game-specific lifecycle and menu bridge; no downloader or manager window |
| Settings, updates, and diagnostics | Schema-versioned preferences and shortcuts, update checks, SHA-256 staging and offline staged-update recovery, active transfer tracking, structured operation events, stable error codes, and redacted local exports |

## Reliability properties

- Unknown or conflicting compatibility evidence disables modded actions and explains what is missing.
- An adapter exposes only capabilities it can enforce; the UI gates controls on that declaration.
- A launched process is not a ready modded session. Readiness requires the expected payload's versioned acknowledgement.
- File changes are staged, journaled, owned, recoverable, and limited to declared roots.
- The UI keeps discovery, review, apply, ready, failure, and recovery as visible states; it never implies a failed operation succeeded.

## Related documents

- [Repository layout](repository-layout.md)
- [UI and UX](ui-ux.md)
- [Game discovery](game-discovery.md)
- [Loading and injection](loading-and-injection.md)
- [Game adapter contract](game-adapter-contract.md)
- [Package transactions and recovery](package-transactions.md)
- [Supported platforms](../reference/supported-platforms.md)
