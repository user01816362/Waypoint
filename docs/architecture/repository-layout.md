# Repository layout

**Status:** Implemented (active virtual Cargo workspace). Rust source stays in its owning Cargo package. GTK, SwiftUI, and WinUI shells and the shared manager workflows are implemented in source, with known feature gaps listed in [FEATURES.md](../../FEATURES.md) and [the update architecture](app-updates.md). Hosted CI builds all three shells and runs automated smoke checks; interactive runtime and accessibility verification and runtime-verified game adapters remain pending (`support/compatibility.json` has `cells: []`). No game adapter or payload is advertised until an exact support cell passes runtime checks.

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
│   ├── domain/                        # game, profile, package, bulk-action types & shared fs_atomic
│   ├── application/                   # user actions, onboarding, launch/runtime contracts, menu schemas
│   ├── compatibility/                 # evidence records, 2-tier capabilities, fail-closed cell matching
│   ├── discovery/                     # read-only discovery (folders, providers), inspect, launch plans, registry
│   ├── catalogs/                      # catalog clients (waypoint-v1, thunderstore.rs), SemVer resolver, cache
│   ├── network/                       # bounded HTTPS client with SSRF/redirect guards
│   ├── packages/                      # zip_validation, metadata, layout, conflicts, config_files, bundle, deploy, recovery
│   ├── profiles/                      # isolation, revisions, JSON import/export, offline share_code.rs, folder sync
│   ├── settings/                      # schema-versioned app preferences and shortcuts
│   ├── diagnostics/                   # locked JSONL activity log and redacted support bundles
│   ├── updates/                       # stable/nightly release checks, SHA-256 staging, offline recovery.rs
│   └── desktop-ffi/                   # c_abi, in-process client, workspace/{deploy,mods/*}, services/storage_cleanup
├── platform/
│   ├── Package.swift                  # SwiftPM manifest for macOS shell & WaypointCore C module
│   ├── include/                       # versioned C ABI header (waypoint_core.h) and module.modulemap
│   ├── windows/                       # WinUI 3 / C++/WinRT shell
│   ├── macos/                         # macOS 27 SwiftUI / AppKit shell
│   └── linux/                         # GTK 4.24 / libadwaita 1.10 shell
├── support/                           # compatibility manifest and official catalog index
├── assets/icons/                      # source artwork and native platform formats
├── packaging/{windows,macos,linux}/   # installable package scripts
├── .github/workflows/                 # hosted CI, builds, and release automation
└── docs/{product,architecture,decisions,reference,user-guide,development}/
```

Implemented Rust packages include all 12 shared crates under `crates/` plus the GTK shell under `platform/linux`. Packaging runs on hosted runners and produces unsigned release candidates after compilation and integrity verification. Platform signing is not configured in the current release pipeline, and no game has runtime-verified support yet. See [README.md](../../README.md) for the single canonical development status summary.

The root `Cargo.toml` is a virtual workspace manifest, so it intentionally has no root `src/`. Each Rust crate owns its `src/lib.rs` or `src/main.rs`; `platform/Package.swift` builds the macOS Swift package from `platform/macos/Sources/Waypoint/` against `platform/include/` (`waypoint_core.h` and `module.modulemap`); and the Windows C++/WinRT project under `platform/windows/` owns its XAML and C++ source. Do not create an empty workspace-root `src/` or duplicate application trees. Add a game adapter or payload directory only when a concrete integration exists and has its own evidence-backed support boundary.

## Ownership rules

- OS APIs/UI live under `platform/<os>` and package work under `packaging/<os>`; shared product rules remain in Rust crates.
- Create game-specific adapter and payload packages only after an exact route has source and runtime evidence.
- Swift and C++ shells call Rust use cases through a small versioned C ABI. The GTK shell uses the same shared Rust API directly, without duplicating storage or policy. Never pass toolkit objects across language boundaries.
- Overlay code owns presentation/state only, not catalogs, installation, profile storage, or desktop navigation.
- Create a crate only for a stable interface, dependency boundary, or separately built artifact.
- Keep Rust source under its Cargo package (`crates/<name>/src` or `platform/linux/src`); never maintain a duplicate root source tree.

## Finding a feature

| Change | Shared Rust | Linux | macOS | Windows |
| --- | --- | --- | --- | --- |
| Game library & launch options | `discovery/src/{lib,folders,providers,inspect,launch}.rs`, `desktop-ffi/src/workspace/library.rs` | `library/` | `Library/` | `Library/` |
| Profile selection, codes & sync | `profiles/src/{lib,share_code}.rs`, `packages/src/bundle.rs`, `desktop-ffi/src/{workspace/profiles,portable}.rs` | `profiles/` | `Profiles/` | `Profiles/` |
| Import, installed mods & deploy | `packages/src/{lib,deploy,layout,conflicts,zip_validation,metadata,recovery}.rs`, `desktop-ffi/src/workspace/{local_import,deploy}.rs`, `desktop-ffi/src/workspace/mods/{mod,listing,toggles,bulk,health}.rs`, `desktop-ffi/src/services/recovery.rs` | `local_packages/` | `Mods/` | `Mods/` |
| Catalog search and installs | `catalogs/src/{lib,thunderstore}.rs`, `desktop-ffi/src/{catalog/,transfers.rs}` | `catalogs/` | `Catalogs/` | `Catalogs/` |
| Configuration | `packages/src/{config_files,configuration}.rs`, `desktop-ffi/src/{config_fields.rs,workspace/schema.rs,workspace/mods/config_files.rs}` | `configuration/` | `Configuration/` | `Configuration/` |
| Preferences, storage & updates | `settings`, `updates/src/{lib,recovery}.rs`, `desktop-ffi/src/{portable.rs,services/{updates,storage_cleanup}.rs}` | `settings/` | `Settings/` | `Settings/` |
| History, transfers & diagnostics | `diagnostics`, `desktop-ffi/src/{protocol/activity.rs,services/recovery.rs,transfers.rs}` | `activity/` | `Activity/` | `Activity/` |
| Isolated C ABI shims | `desktop-ffi/src/c_abi.rs`, `platform/include/{waypoint_core.h,module.modulemap}` | in-process `ManagerClient` | `Bridge/` | `CoreClient.*` |

Shared paths start in `crates/` (except the shared C ABI header and modulemap under `platform/include/`). The native source roots are `platform/linux/src/`, `platform/macos/Sources/Waypoint/`, and `platform/windows/`. Rust command definitions live in `desktop-ffi/src/protocol/messages.rs`. Swift bridge calls live in `Bridge/` and stored application state in `Navigation/ShellModel.swift`.

Register new GTK sources in `platform/linux/po/POTFILES.in`. SwiftPM discovers Swift files beneath `platform/macos/Sources/Waypoint/`. Give Swift sources unique filenames throughout the target. Register Windows translation units in `WaypointWindows.vcxproj` with unique object names. Only `MainWindow.xaml.cpp` includes the generated window implementation.
