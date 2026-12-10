# Waypoint

Waypoint is a cross-platform game mod manager in development. It is being built to help players find supported game installations, organize mod profiles, manage packages, and launch games with a clear view of compatibility and recovery status.

## Planned features

- **Game library:** detect supported installations, show compatibility details, and keep multiple installations organized.
- **Profiles:** create, copy, switch, import, and export isolated mod setups with their own settings.
- **Mods and catalogs:** browse packages, inspect versions and dependencies, work offline with cached information, and manage updates.
- **Safe changes:** review package contents, apply changes through recoverable transactions, and restore files managed by Waypoint.
- **Launch and recovery:** use vanilla, modded, offline, and recovery modes when the selected game integration supports them.
- **Diagnostics:** review operation history and prepare a redacted support report.
- **Native desktop experience:** use platform controls on Windows, macOS, and Linux, with keyboard and accessibility support.
- **Game menu:** provide a separate in-game menu for each game integration that has been verified.

## Development status

Waypoint is at an early implementation stage. The Rust compatibility checker is implemented, and GitHub Actions checks it on Windows, macOS, and Linux. The desktop application, manager features, game integrations, and in-game menu are still being developed. No game currently has runtime-verified support, and there is no installer or playable release to download yet.

## Project information

- [First-release features](FEATURES.md)
- [Product scope](docs/product/first-release-scope.md)
- [Architecture](docs/architecture/overview.md)
- [Supported platform status](docs/reference/supported-platforms.md)
- [Documentation index](docs/README.md)
- [Development and contribution guide](CONTRIBUTING.md)
- [GitHub repository](https://github.com/user01816362/Waypoint)
