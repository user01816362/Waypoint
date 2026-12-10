# Waypoint

Waypoint is a cross-platform game mod manager in development. It is being built to help players find supported game installations, organize mod profiles, manage packages, and launch games with a clear view of compatibility and recovery status.

## Product

- **Game library:** detect supported installations, show compatibility details, and keep multiple installations organized.
- **Profiles:** create, copy, switch, import, and export isolated mod setups with their own settings.
- **Mods and catalogs:** browse packages, inspect versions and dependencies, work offline with cached information, and manage updates.
- **Safe changes:** review package contents, apply changes through recoverable transactions, and restore files managed by Waypoint.
- **Launch and recovery:** play normally or with a supported mod setup, work offline, and recover interrupted changes.
- **Diagnostics:** review operation history and prepare a redacted support report.
- **Native desktop experience:** use platform controls on Windows, macOS, and Linux, with keyboard and accessibility support.
- **Game menu:** provide a separate in-game menu for each game integration that has been verified.

## Development status

Waypoint is in active development. The Rust workspace contains compatibility checks, domain types, isolated profile storage, catalog metadata handling, package staging, onboarding and launch state rules, settings, redacted diagnostics, update checking, digest-verified download staging, and the versioned native-shell C ABI. The native shells use English source resources: Swift package strings on macOS, gettext catalogs on Linux, and WinUI resource files on Windows. These are localization foundations, not translated releases; shared-core error messages still need structured codes and localized presentation. Linux packages compile the currently listed gettext catalogs. Canonical artwork and platform icon files are stored in `assets/icons/`.

The native shell screens and workflows remain incomplete, as do catalog and package operations, game discovery/launch, platform installer/update handoff, and verified game adapters. No game has runtime-verified support, so modded launch remains disabled. GitHub Actions requests an unsigned nightly release on every push to `main` and on its daily schedule. After all platform packages pass build and integrity checks, it creates the nightly tag, prerelease, checksums, and build-provenance attestation. Operating systems may show security warnings because the packages are unsigned; Windows MSIX testing may require elevated installation. A nightly with no verified game cells is a manager preview and must say modded launch is unavailable. Stable publication additionally requires runtime-verified support for every declared platform. A manually selected stable version creates its missing tag only after those gates pass.

## Project information

- [First-release features](FEATURES.md)
- [Product scope](docs/product/first-release-scope.md)
- [Architecture](docs/architecture/overview.md)
- [Supported platform status](docs/reference/supported-platforms.md)
- [Release package formats and integrity checks](docs/release-packages.md)
- [Localization guide](docs/development/localization.md)
- [Documentation index](docs/README.md)
- [Development and contribution guide](CONTRIBUTING.md)
- [GitHub repository](https://github.com/user01816362/Waypoint)
