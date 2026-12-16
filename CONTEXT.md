# Waypoint product context

This glossary defines Waypoint's product terms so the manager, adapter, and game menu use the same language. See [the reference glossary](docs/reference/glossary.md) for quick lookup definitions.

## Product concepts

**Game installation**:
A particular installed copy of a game, identified by its path and observed build evidence.
_Avoid_: Game entry when referring to the installed copy.

**Support cell**:
One exact combination of game build, operating system, CPU, runtime, loader, execution environment, and graphics/input route with its own evidence and capability status.
_Avoid_: General game support when only one combination has been verified.

**Preset (internal: Profile)**:
An isolated set of package versions, enabled states, load order, and package configuration for a game installation. User-facing desktop UI and user guides call this a **Preset**; internal Rust types, persisted schemas, and versioned ABI commands use `profile`.
_Avoid_: Modpack when referring to editable local state, or exposing raw `profile` identifiers in user-facing labels.

**Standard launch**:
A launch through the game's normal route, with Waypoint's payload disabled or restored.
_Avoid_: Default launch.

**Mod package**:
A versioned installable game extension identified by package ID and provenance.
_Avoid_: Mod when the package artifact and its installed state need to be distinguished.

**Catalog source**:
A user-approved remote or local origin that publishes package metadata.
_Avoid_: Trusted catalog unless Waypoint has verified a specific trust property.

**Ownership manifest**:
The `.waypoint-package.json` inventory stored beside each immutable package version in Waypoint's private package store, recording exact file paths, byte sizes, and SHA-256 digests.
_Avoid_: Managed files when referring to private-store ownership evidence.

**Deployment**:
The optional, user-confirmed transactional operation that writes an active preset's enabled package files and config overrides into a game installation folder, with automatic layout normalization, protected save directories, vanilla backups, SHA-256 verification, and vanilla restore. Deployment does not enable verified modded launch or an in-game menu.
_Avoid_: Conflating game-folder file deployment with verified modded launch.

**Deployment journal**:
The `deployments/<installation_id>/journal.json` transaction record (plus SHA-256-verified backups of overwritten pre-existing files) used to verify deployed files, restore vanilla state, and recover crash-interrupted deployments.
_Avoid_: Mixing deployment journals with private-store ownership manifests.

**Share code**:
A compact, offline `waypoint-profile:v1:` text string containing a deflated, URL-safe base64-encoded preset archive that can be pasted and previewed without any account or server.
_Avoid_: Cloud link or sync token.

**Portable bundle**:
A self-contained ZIP export containing a preset definition together with user-selected locally stored package files for offline transfer between devices.
_Avoid_: Plain JSON preset export when local package bytes are included.

**Runtime inspection**:
Bounded, read-only scanning of an installation directory to observe executable format, CPU architecture, engine, execution environment (native, Proton, Rosetta, or emulation), and present loader files. Inspection records descriptive evidence only and never grants compatibility support.
_Avoid_: Calling runtime inspection compatibility verification.

**Preset health**:
A diagnostic summary for a preset reporting missing or disabled dependencies, SHA-256 file conflicts across enabled mods, and available catalog updates, with safe 1-click fixes such as enabling required dependencies.
_Avoid_: Claiming a healthy preset guarantees in-game runtime compatibility.

**Operation**:
A user-requested action with a visible lifecycle, result, and recovery state.
_Avoid_: Task when referring to a durable install, update, deployment, launch, or recovery action.

## Runtime concepts

**Capability tiers**:
Two independently verified tiers declared in `CompatibilityCell.capabilities` (`crates/compatibility`): Tier 1 covers verified identity, content deployment, and loader orchestration; Tier 2 covers Waypoint's pure-Rust payload and in-game menu with a versioned `RuntimeHandshake`. All capability flags default to `false` (fail-closed).
_Avoid_: Implying Tier 1 file deployment grants Tier 2 in-game menu support.

**Adapter**:
A game/build-specific integration that declares the supported load route and capabilities for one or more support cells.
_Avoid_: Universal injector.

**Payload**:
Waypoint-owned code loaded into a supported game's process by a verified adapter.
_Avoid_: Manager when referring to code running inside the game.

**Game menu**:
The in-game interface drawn through the game's verified graphics and input integration.
_Avoid_: Desktop UI when referring to the in-game surface.
