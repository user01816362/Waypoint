# Linux shell

This directory owns the Waypoint desktop shell implemented with GTK 4 Rust bindings. Use libadwaita only for GNOME-specific styling and behavior. The shell calls the shared Rust application API; core package/profile/runtime rules remain in shared crates.

Declare supported distribution/Flatpak runtime and minimum GTK API baselines. Record native package dependencies, sandbox/portal behavior, CPU architectures, and packaging format when implementation starts. Keep distributable package recipes in [`../../packaging/linux`](../../packaging/linux).

Linux desktop environments differ. Document tested combinations rather than promising identical behavior everywhere. Local builds are not used; GitHub Actions is the Linux build environment.
