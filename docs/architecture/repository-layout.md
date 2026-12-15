# Repository layout

**Status:** active virtual Cargo workspace. Rust source stays in its owning Cargo package. GTK, SwiftUI, and WinUI shells and the shared manager workflows are implemented in source, with known feature gaps listed in [FEATURES.md](../../FEATURES.md) and [the update architecture](app-updates.md). The shells still need hosted build and interactive runtime verification. No game adapter or payload is advertised until an exact support cell passes runtime checks.

```text
Waypoint/
├── Cargo.toml                         # workspace and shared lint policy
├── Cargo.lock
├── README.md
├── AGENTS.md
├── AGENT.md
├── FEATURES.md
├── SECURITY.md
├── crates/
│   ├── domain/                        # game, profile, package types & shared fs_atomic
│   ├── application/                   # user actions, launch/runtime contracts, menu schemas
│   ├── compatibility/                 # evidence records, 2-tier capabilities, cell matching
│   ├── discovery/                     # read-only install discovery and local registry
│   ├── catalogs/                      # catalog clients, SemVer resolver, metadata cache
│   ├── network/                       # bounded HTTPS client with SSRF/redirect guards
│   ├── packages/                      # archive validation, ownership, staging, recovery
│   ├── profiles/                      # isolation, import/export, revisions, folder sync
│   ├── settings/                      # schema-versioned app preferences and shortcuts
│   ├── diagnostics/                   # locked JSONL activity log and redacted support bundles
│   ├── updates/                       # stable/nightly release checks and SHA-256 staging
│   └── desktop-ffi/                   # versioned JSON C ABI and in-process Rust client
├── platform/
│   ├── include/                       # versioned C ABI header and modulemap
│   ├── windows/                       # WinUI 3 / C++/WinRT shell
│   ├── macos/                         # SwiftUI 27 / AppKit shell
│   └── linux/                         # GTK 4.24 / libadwaita 1.10 shell
├── support/                           # compatibility manifest and official catalog index
├── assets/icons/                      # source artwork and native platform formats
├── packaging/{windows,macos,linux}/   # installable package scripts
├── .github/workflows/                 # hosted CI, builds, and release automation
└── docs/{product,architecture,decisions,reference,user-guide,development}/
```

Implemented Rust packages include all 12 shared crates under `crates/` plus the GTK shell under `platform/linux`. Packaging runs on hosted runners and produces unsigned release candidates after compilation and integrity verification. Platform signing is not configured in the current release pipeline, and no game has runtime-verified support yet. See [README.md](../../README.md) for the single canonical development status summary.

The root `Cargo.toml` is a virtual workspace manifest, so it intentionally has no root `src/`. Each Rust crate owns its `src/lib.rs` or `src/main.rs`; the macOS Swift package uses `Sources/`, and the Windows C++/WinRT project owns its XAML and C++ source. Do not create an empty workspace-root `src/` or duplicate application trees. Add a game adapter or payload directory only when a concrete integration exists and has its own evidence-backed support boundary.

## Ownership rules

- OS APIs/UI live under `platform/<os>` and package work under `packaging/<os>`; shared product rules remain in Rust crates.
- Create game-specific adapter and payload packages only after an exact route has source and runtime evidence.
- Swift and C++ shells call Rust use cases through a small versioned C ABI. The GTK shell uses the same shared Rust API directly, without duplicating storage or policy. Never pass toolkit objects across language boundaries.
- Overlay code owns presentation/state only, not catalogs, installation, profile storage, or desktop navigation.
- Create a crate only for a stable interface, dependency boundary, or separately built artifact. Keep research reports/downloads outside this repository.
- Keep Rust source under its Cargo package (`crates/<name>/src` or `platform/linux/src`); never maintain a duplicate root source tree.

## Finding a feature

| Change | Shared Rust | Linux | macOS | Windows |
| --- | --- | --- | --- | --- |
| Game library & launch options | `discovery`, `desktop-ffi/src/workspace/library.rs` | `library/` | `Library/` | `Library/` |
| Profile selection and sync | `profiles`, `desktop-ffi/src/workspace/profiles.rs` | `profiles/` | `Profiles/` | `Profiles/` |
| Import, installed mods & deploy | `packages`, `desktop-ffi/src/workspace/{local_import,deploy}.rs`, `workspace/mods/` | `local_packages/` | `Mods/` | `Mods/` |
| Catalog search and installs | `catalogs`, `desktop-ffi/src/catalog/` | `catalogs/` | `Catalogs/` | `Catalogs/` |
| Configuration | `packages/src/config_files.rs`, `desktop-ffi/src/workspace/mods/config_files.rs` | `configuration/` | `Configuration/` | `Configuration/` |
| Preferences, storage & updates | `settings`, `updates`, `desktop-ffi/src/services/storage_cleanup.rs` | `settings/` | `Settings/` | `Settings/` |
| History and diagnostics | `diagnostics`, `desktop-ffi/src/protocol/activity.rs` | `activity/` | `Activity/` | `Activity/` |
| Isolated C ABI shims | `desktop-ffi/src/c_abi.rs` | in-process `ManagerClient` | `Bridge/` | `CoreClient.*` |

Shared paths start in `crates/`. The native source roots are `platform/linux/src/`, `platform/macos/Sources/Waypoint/` and `platform/windows/`. Rust command definitions live in `desktop-ffi/src/protocol/messages.rs`. Swift bridge calls live in `Bridge/` and stored application state in `Navigation/ShellModel.swift`.

Register new GTK sources in `platform/linux/po/POTFILES.in`. SwiftPM discovers Swift files beneath the target directory. Give Swift sources unique filenames throughout the target. Register Windows translation units in `WaypointWindows.vcxproj` with unique object names. Only `MainWindow.xaml.cpp` includes the generated window implementation.
