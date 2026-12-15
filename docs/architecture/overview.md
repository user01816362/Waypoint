# System architecture

**Status:** shared Rust manager foundations, native desktop shells, profile/catalog workflows, dependency cascade previews & atomic bulk toggles, load-order reordering, SHA-256 file-conflict detection, profile health diagnostics, lossless `.cfg`/`.ini` + `waypoint.config.json` v1 typed editing, portable profile ZIPs & offline `waypoint-profile:v1:` share codes, read-only Steam/Epic/Heroic/folder observations + binary/runtime inspection, a reusable crash-recoverable deployment/vanilla-restore engine, and standard Steam/macOS local launch handoffs are implemented in source. Self-update installation/rollback, concrete game adapters, and runtime-verified support cells remain incomplete. See [README.md](../../README.md) for the single canonical development status summary.

## System boundaries

```mermaid
flowchart LR
    WIN["Windows WinUI 3 / C++ shell"] --> ABI["Versioned C ABI (desktop-ffi)"]
    MAC["macOS SwiftUI 27 / AppKit shell"] --> ABI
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

Use platform-native controls in each shell: WinUI 3 with C++/WinRT on Windows 11 26H2, SwiftUI with AppKit integration on macOS 27, and GTK 4.24/libadwaita 1.10 on Ubuntu 26.10. Windows/macOS shells may contain C++/Swift UI glue; Waypoint-owned manager logic, game integration, and payload remain Rust. Build against the current stable SDKs selected for these explicit release baselines. Do not add older-OS availability fallbacks.

Per-OS shells offer equivalent tasks and states while preserving platform navigation, dialogs, menus, keyboard conventions, accessibility, text input, packaging, and clear unsigned-package trust warnings.

## In-game menu

The menu is not an OS-native desktop window. It is drawn through the game's graphics path and routed through its input/lifecycle integration. Keep overlay state and rendering separate from launcher UI. See [UI and UX](ui-ux.md) and [loading and injection](loading-and-injection.md).

## Core responsibilities

| Area | Owns |
|---|---|
| Domain and application | Game/install/profile/package types and user-action orchestration |
| Compatibility | Evidence collection, compatibility records, support status and capability matching |
| Platform shell | Read-only discovery, canonical paths, OS dialogs, process launch, OS integration |
| Catalogs and packages | Catalog clients, metadata cache, dependencies, safe archives and ownership transactions |
| Profiles | Per-profile enabled state/config, import/export, revisions and sync-folder conflicts |
| Adapter registry | Exact game/runtime/loader/payload declaration and supported operations |
| Payload | Game-specific lifecycle and menu bridge; no downloader or manager window |
| Diagnostics | Structured operation events, stable error codes and redacted local exports |

## Reliability properties

- Unknown or conflicting compatibility evidence disables modded actions and explains what is missing.
- An adapter exposes only capabilities it can enforce; the UI gates controls on that declaration.
- A launched process is not a ready modded session. Readiness requires the expected payload's versioned acknowledgement.
- File changes are staged, journaled, owned, recoverable, and limited to declared roots.
- The UI keeps discovery, review, apply, ready, failure, and recovery as visible states; it never implies a failed operation succeeded.

## Related documents

- [Repository layout](repository-layout.md)
- [UI and UX](ui-ux.md)
- [Loading and injection](loading-and-injection.md)
- [Game adapter contract](game-adapter-contract.md)
- [Package transactions and recovery](package-transactions.md)
