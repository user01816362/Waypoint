# Linux shell

This directory owns the Waypoint desktop shell implemented with GTK 4 Rust bindings. GTK provides the widgets; libadwaita supplies the system-aware application color-scheme API and initializes that integration. The shell calls the same shared Rust application API used by the C ABI, rather than accessing storage or reimplementing product rules in UI code.

The Linux desktop baseline is Ubuntu 26.10 with GTK 4.24 and libadwaita 1.10. Build with gtk-rs 0.11.5's `v4_24` API surface and libadwaita-rs 0.9.2's `gtk_v4_24` and `v1_10` API surfaces. Do not add older GTK/libadwaita compatibility branches or use APIs deprecated by these baselines. GitHub Actions uses its Ubuntu 26.04 hosted runner with a digest-pinned Canonical Ubuntu 26.10 container for the Linux build and package steps; the selected Linux baseline is Ubuntu 26.10. See the [GTK stable source index](https://download.gnome.org/sources/gtk/), [libadwaita 1.10 API reference](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1.10/), and [Ubuntu 26.10 GTK package](https://packages.ubuntu.com/stonking/libgtk-4-dev).

Keep GTK controls and desktop integration aligned with the Ubuntu 26.10 runtime. Record native package dependencies, sandbox/portal behavior, CPU architectures, and package format in the release documentation. Keep installable package scripts in [`../../packaging/linux`](../../packaging/linux).

Linux desktop environments differ. Document tested combinations rather than promising identical behavior everywhere. Local builds are not used; GitHub Actions is the Linux build environment.

See the [root README](../../README.md#development-status) for the canonical cross-platform implementation status. On Linux, the shell uses `AdwStyleManager` with `ColorScheme::Default` (live theme switching), libadwaita semantic CSS tokens for padded cards, single-instance window activation, asynchronous worker threads for all manager requests, and compact mod/library cards with generation-guarded refreshes. No game adapter is runtime-verified yet, so modded launch and game-directory installs remain unavailable.
