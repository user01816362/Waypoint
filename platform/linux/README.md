# Linux shell

This directory owns the Waypoint desktop shell implemented with GTK 4 Rust bindings. Use libadwaita only for GNOME-specific styling and behavior. The shell calls the same shared Rust application API used by the C ABI, rather than accessing storage or reimplementing product rules in UI code.

Use current stable [GTK 4](https://www.gtk.org/) and [gtk-rs](https://github.com/gtk-rs/gtk4-rs); GTK 4.24.2 was latest stable in the 2026-12-10 research review, while gtk4-rs exposes version-gated APIs. Pin the GTK API floor to the selected distribution/runtime, gate newer API use by that floor, and treat deprecated GTK API use in Waypoint-owned code as a build error. Avoid deprecated APIs such as GTK entry completion and legacy picture constructors/aspect-ratio setters.

Declare supported distribution/Flatpak runtime and minimum GTK API baselines. Use libadwaita only for a GNOME-specific shell. Record native package dependencies, sandbox/portal behavior, CPU architectures, and package format before implementation. Keep installable package scripts in [`../../packaging/linux`](../../packaging/linux).

Linux desktop environments differ. Document tested combinations rather than promising identical behavior everywhere. Local builds are not used; GitHub Actions is the Linux build environment.
