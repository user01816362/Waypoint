# Platform shells

Each OS-specific desktop UI and operating-system integration lives in its own subdirectory. The macOS SwiftUI and Windows WinUI shells call shared Rust use cases through the versioned C ABI v6 declared in [`include/waypoint_core.h`](include/waypoint_core.h); the Linux GTK shell calls the same versioned command contract through a safe in-process Rust client (`waypoint_desktop_ffi::ManagerClient`). Each shell owns native presentation, accessibility, file dialogs, OS lifecycle, and packaging integration while keeping shared product rules in Rust crates.

## Shell index

| Path | Role | OS and SDK baseline |
|---|---|---|
| [`include/waypoint_core.h`](include/waypoint_core.h) | Shared C ABI v6 header and Clang modulemap | Shared across macOS and Windows shells |
| [`Package.swift`](Package.swift) | Swift Package Manager manifest for the macOS executable and test target | Swift `6.4`, macOS `27` |
| [`macos/README.md`](macos/README.md) | macOS desktop shell (SwiftUI + AppKit) | macOS 27 (`arm64`), Xcode 27, Swift `6.4`, Liquid Glass control styles |
| [`windows/README.md`](windows/README.md) | Windows desktop shell (WinUI 3 / C++/WinRT) | Windows 11 26H2 (`10.0.26300.0+`), Windows SDK `10.0.28000.0`, Windows App SDK `2.7.2`, C++/WinRT `3.1.261203.4` |
| [`linux/README.md`](linux/README.md) | Linux desktop shell (GTK 4 / libadwaita) | Ubuntu `26.10` (`x86_64`), GTK `4.24` (`gtk4-rs 0.11.5`), libadwaita `1.10` (`libadwaita-rs 0.9.2`), `gettext-rs 0.9.0` |

## Shared workspace and feature parity

All three desktop shells present the same game-scoped information architecture and manager workflows using native controls:

- **Navigation:** top-level **Library**; active-game sections (**Mods**, **Presets**, and **Configuration**); and **Settings** (including folded **Diagnostics & Recovery**).
- **Persistent workspace chrome:** a header game-and-preset switcher with quick Back and Play controls, a **Downloads** popover shown while transfers are active, and an auto-surfacing **Global Recovery** banner when interrupted private-store or game-folder deployment transactions require review.
- **Core workflows:** installation discovery and manual folder selection, Preset Health Doctor, optional user-confirmed transactional game-folder deployment/verification/vanilla restore, catalog browsing and local package drag-and-drop import, native load-order reordering, trailing master-detail inspectors with collapsed Technical Details, lossless `.cfg`/`.ini` and `waypoint.config.json` editing with 3-way unsaved guards, `waypoint-profile:v1:` share codes and portable bundles, storage cleanup, staged app-update recovery, live OS theme synchronization, and CI-verified English localization.

No game adapter is runtime-verified yet (`support/compatibility.json` has `cells: []`), so verified modded launch and the in-game menu remain unavailable across all shells.

## Related documentation

- [Repository layout](../docs/architecture/repository-layout.md)
- [Desktop and in-game UI/UX](../docs/architecture/ui-ux.md)
- [Localization guide](../docs/development/localization.md)
- [Supported platforms](../docs/reference/supported-platforms.md)
