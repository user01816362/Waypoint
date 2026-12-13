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
├── crates/
│   ├── domain/                        # game, profile, package, compatibility state
│   ├── application/                   # user actions and orchestration
│   ├── compatibility/                 # evidence records and matching
│   ├── discovery/                     # read-only install discovery and local registry
│   ├── catalogs/                      # catalog clients and metadata cache
│   ├── packages/                      # dependencies, archive checks, transactions
│   ├── profiles/                      # isolation, import/export, revision conflicts
│   ├── diagnostics/                   # structured, redacted diagnostics
│   ├── desktop-ffi/                   # versioned JSON C ABI for native shells
├── platform/
│   ├── windows/                       # WinUI 3/C++/WinRT shell
│   ├── macos/                         # SwiftUI/AppKit shell
│   └── linux/                         # GTK 4 shell
├── assets/icons/                      # source artwork and native platform formats
├── packaging/{windows,macos,linux}/   # installable package scripts
├── .github/workflows/                 # hosted CI, builds, and release automation
└── docs/{product,architecture,decisions,reference,user-guide,development}/
```

Implemented Rust packages currently include `crates/compatibility`, `crates/discovery`, `crates/domain`, `crates/profiles`, `crates/catalogs`, `crates/network`, `crates/packages`, `crates/application`, `crates/settings`, `crates/diagnostics`, `crates/updates`, `crates/desktop-ffi`, and the GTK package under `platform/linux`. Each OS directory contains its native shell. Packaging runs on hosted workers and produces unsigned release candidates after compilation and integrity verification. Platform signing is not configured in the current release pipeline. No game has runtime-verified support. Manager gaps remain in package-defined configuration schemas and app-update installation and rollback.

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
| Game library | `discovery`, `desktop-ffi/src/workspace/library.rs` | `library/` | `Library/` | `Library/` |
| Profile selection and sync | `profiles`, `desktop-ffi/src/workspace/profiles.rs` | `profiles/` | `Profiles/` | `Profiles/` |
| Import and installed mods | `packages`, `desktop-ffi/src/workspace/local_import.rs` | `local_packages/` | `Mods/` | `Mods/` |
| Catalog search and installs | `catalogs`, `desktop-ffi/src/catalog/` | `catalogs/` | `Catalogs/` | `Catalogs/` |
| Configuration | `desktop-ffi/src/config_fields.rs` | `configuration/` | `Configuration/` | `Configuration/` |
| Preferences and updates | `settings`, `updates` | `settings/` | `Settings/` | `Settings/` |
| History and diagnostics | `diagnostics`, `desktop-ffi/src/protocol/activity.rs` | `activity/` | `Activity/` | `Activity/` |

Shared paths start in `crates/`. The native source roots are `platform/linux/src/`, `platform/macos/Sources/Waypoint/` and `platform/windows/`. Rust command definitions live in `desktop-ffi/src/protocol/messages.rs`. Swift bridge calls live in `Bridge/` and stored application state in `Navigation/ShellModel.swift`.

Register new GTK sources in `platform/linux/po/POTFILES.in`. SwiftPM discovers Swift files beneath the target directory. Give Swift sources unique filenames throughout the target. Register Windows translation units in `WaypointWindows.vcxproj` with unique object names. Only `MainWindow.xaml.cpp` includes the generated window implementation.
