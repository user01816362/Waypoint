# Linux shell

This directory owns the Waypoint desktop shell implemented with GTK 4 and libadwaita Rust bindings (`waypoint-linux-shell`). GTK provides the widgets; libadwaita provides adaptive navigation, system color-scheme integration, banners, and alert dialogs. The shell calls the same shared Rust command API used by the C ABI (`waypoint_desktop_ffi::ManagerClient`) rather than accessing storage or duplicating product rules in UI code.

## Platform baseline

The Linux desktop baseline is Ubuntu `26.10` (`x86_64`) with GTK `4.24` (`gtk4-rs 0.11.5`, feature `v4_24`), libadwaita `1.10` (`libadwaita-rs 0.9.2`, features `gtk_v4_24` and `v1_10`), and `gettext-rs 0.9.0` (`gettext-system`). Do not add older GTK or libadwaita compatibility branches or use APIs deprecated by these baselines. GitHub Actions runs on `ubuntu-26.04` inside a digest-pinned Canonical `ubuntu:26.10` container for Linux build, test, and package steps. See the [GTK stable source index](https://download.gnome.org/sources/gtk/), [libadwaita 1.10 API reference](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1.10/), and [Ubuntu 26.10 GTK package](https://packages.ubuntu.com/stonking/libgtk-4-dev).

See [release packages](../../docs/release-packages.md), [Linux packaging](../../packaging/linux/README.md), and the [localization guide](../../docs/development/localization.md) for package dependencies, `AppImage` and `.tar.zst` bundling, and catalog requirements. Linux desktop environments differ; document tested combinations rather than promising identical behavior everywhere. Local builds are not used; GitHub Actions is the Linux build environment.

## Source layout

```text
platform/linux/
├── Cargo.toml                  # waypoint-linux-shell crate (feature: native-ui)
├── po/                         # POTFILES.in (49 Rust files), LINGUAS, waypoint.pot, en.po
└── src/
    ├── main.rs                 # App startup, CSS, header bar, global recovery banner, close guard
    ├── navigation.rs           # Section actions, shortcut conflict checks, accelerators
    ├── async_bridge.rs         # Off-UI worker thread dispatch for manager requests
    ├── dialogs.rs              # adw::AlertDialog 3-way guards, confirmations, gtk::FileLauncher
    ├── errors.rs               # Localized manager error code mapping (29 codes)
    ├── library/                # Game cards, discovery, installations, launch options
    ├── profiles/               # Presets, scope, share codes, bundles, history, folder sync
    ├── local_packages/         # Installed mods, DnD import, load order, toggles, health, deploy
    ├── catalogs/               # Sources, search, release plans, install previews
    ├── configuration/          # .cfg/.ini typed forms, raw text, JSON editor, dirty guards
    ├── activity/               # Diagnostics & Recovery, 91 localized event codes, downloads popover
    └── settings/               # Preferences, shortcuts, updates, staged-update recovery, cleanup
```

Register any new `.rs` file that calls `gettext` or `ngettext` in [`po/POTFILES.in`](po/POTFILES.in).

## Implemented shell behavior

- **Game-scoped workspace and theme sync:** `adw::NavigationSplitView` paired with `adw::ViewSwitcherSidebar`, `adw::ViewStack`, `adw::HeaderBar` (Back to Library, game/preset switcher popover, Play button, and active Downloads popover), and an auto-surfacing `adw::Banner` global recovery banner. `adw::StyleManager` with `ColorScheme::Default` provides live theme switching with libadwaita semantic CSS tokens, single-instance window activation, and asynchronous worker threads for all manager requests.
- **Mods, deployment, and inspectors:** native GTK 4 drag-and-drop archive import and load-order handles, compact scannable mod rows with queued optimistic toggles and generation-guarded refreshes, `adw::OverlaySplitView` trailing inspectors with collapsed Technical Details, Preset Health Doctor, and optional user-confirmed transactional game-folder deployment, verification, vanilla restore, and interrupted-deployment recovery.
- **Configuration, storage, and safe I/O:** lossless `.cfg`/`.ini` typed forms and Raw Text mode, `gtk::FileLauncher` Open Config Folder integration, `waypoint.config.json` support, 3-way `adw::AlertDialog` Save/Discard/Keep Editing guards across page switches and `window.connect_close_request`, offline `waypoint-profile:v1:` share codes, portable bundles, storage cleanup, staged app-update recovery, and shared `waypoint_domain::fs_atomic` atomic/no-follow file I/O.

## Hosted CI checks

GitHub Actions validates the Linux shell with:

- `cargo clippy --keep-going --locked -p waypoint-linux-shell --features native-ui --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`
- `dbus-run-session -- xvfb-run -a cargo test --locked -p waypoint-linux-shell --features native-ui --bin waypoint --target x86_64-unknown-linux-gnu -- --test-threads=1`
- Checksum-pinned GNU gettext 1.0 extraction/catalog parity (`po/POTFILES.in`, `po/waypoint.pot`, `po/en.po`) plus `check_error_resources.py` and `check_activity_resources.py`.

## Current status boundary

See the [root README](../../README.md#development-status) for the canonical cross-platform implementation status. Optional user-confirmed transactional game-folder deployment, verification, vanilla restore, and recovery are implemented in source; no game adapter is runtime-verified yet, so verified modded launch and the in-game menu remain unavailable.
