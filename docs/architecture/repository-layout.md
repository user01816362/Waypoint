# Repository layout

**Status:** active virtual Cargo workspace. Rust source stays in its owning Cargo package. Initial GTK, SwiftUI, and WinUI shell source and per-platform package scripts exist; their full user workflows and the game integrations are still being implemented.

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

Implemented Rust packages currently include `crates/compatibility`, `crates/domain`, `crates/profiles`, `crates/catalogs`, `crates/network`, `crates/packages`, `crates/application`, `crates/settings`, `crates/diagnostics`, `crates/updates`, `crates/desktop-ffi`, and the GTK package under `platform/linux`. Each OS directory contains an initial native shell. The packaging scripts produce a release candidate only after hosted compilation, signing, and verification pass. No game has runtime-verified support, and the manager flows are not yet feature complete.

The root `Cargo.toml` is a virtual workspace manifest, so it intentionally has no root `src/`. Each Rust crate owns its `src/lib.rs` or `src/main.rs`; the macOS Swift package uses `Sources/`, and the Windows C++/WinRT project owns its XAML and C++ source. Do not create an empty workspace-root `src/` or duplicate application trees. Add a game adapter or payload directory only when a concrete integration exists and has its own evidence-backed support boundary.

## Ownership rules

- OS APIs/UI live under `platform/<os>` and package work under `packaging/<os>`; shared product rules remain in Rust crates.
- Create game-specific adapter and payload packages only after an exact route has source and runtime evidence.
- Swift and C++ shells call Rust use cases through a small versioned C ABI. The GTK shell uses the same shared Rust API directly, without duplicating storage or policy. Never pass toolkit objects across language boundaries.
- Overlay code owns presentation/state only, not catalogs, installation, profile storage, or desktop navigation.
- Create a crate only for a stable interface, dependency boundary, or separately built artifact. Keep research reports/downloads outside this repository.
- Keep Rust source under its Cargo package (`crates/<name>/src` or `platform/linux/src`); never maintain a duplicate root source tree.
