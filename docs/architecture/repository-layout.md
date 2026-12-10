# Repository layout

**Status:** active workspace structure. The virtual Cargo workspace and compatibility crate exist; remaining members are added as their contracts are implemented.

```text
Waypoint/
├── Cargo.toml                         # workspace and shared lints when implementation begins
├── Cargo.lock
├── README.md
├── AGENTS.md
├── AGENT.md
├── FEATURES.md
├── apps/
│   ├── desktop/                       # app entry and shared UI composition
│   └── game-payload/                  # separate Rust payload artifact
├── crates/
│   ├── domain/                        # game, profile, package, compatibility state
│   ├── application/                   # user actions and orchestration
│   ├── compatibility/                 # evidence records and matching
│   ├── catalogs/                      # catalog clients and metadata cache
│   ├── packages/                      # dependencies, archive checks, transactions
│   ├── profiles/                      # isolation, import/export, revision conflicts
│   ├── manager-platform/              # discovery, paths, process launch, OS capabilities
│   ├── runtime-contract/              # adapter/payload lifecycle contracts
│   ├── diagnostics/                   # structured, redacted diagnostics
│   ├── desktop-ui-contract/           # stable UI-facing commands and view state
│   └── overlay-ui/                    # game-menu state/view only
├── adapters/
│   ├── games/<game-id>/               # game/build-specific adapter
│   └── runtimes/{mono,il2cpp}/        # separate runtime integrations when verified
├── platform/
│   ├── windows/                       # WinUI 3/C++/WinRT shell
│   ├── macos/                         # SwiftUI/AppKit shell
│   └── linux/                         # GTK 4 shell
├── assets/{icons,locales/en}/
├── packaging/{windows,macos,linux}/
├── .github/workflows/                 # hosted CI, builds, and release automation
└── docs/{product,architecture,decisions,reference,user-guide,development}/
```

Implemented workspace packages currently include `crates/compatibility`, `crates/domain`, and `crates/profiles`. Add packages under `crates/` as their contracts become concrete. Do not create empty workspace packages just to mirror this diagram. The root manifest is a virtual workspace and does not use a root `src/` directory.

## Ownership rules

- The desktop app and game payload are separate build artifacts and process boundaries.
- OS APIs/UI live under `platform/<os>` and signing/package work under `packaging/<os>`; shared business rules remain in Rust crates.
- Game/build/runtime assumptions live in `adapters`, not generic discovery or UI code.
- Platform shells call Rust use cases through a small versioned C ABI. Never pass toolkit objects across it.
- Overlay code owns presentation/state only, not catalogs, installation, profile storage, or desktop navigation.
- Create a crate only for a stable interface, dependency boundary, or separately built artifact. Keep research reports/downloads outside this repository.
- Keep Rust source under its Cargo package (`crates/<name>/src` or `apps/<name>/src`); never maintain a duplicate root source tree.
