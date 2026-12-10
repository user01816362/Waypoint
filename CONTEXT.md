# Waypoint product context

This glossary defines Waypoint's product terms so the manager, adapter, and game menu use the same language.

## Product concepts

**Game installation**:
A particular installed copy of a game, identified by its path and observed build evidence.
_Avoid_: Game entry when referring to the installed copy.

**Support cell**:
One exact combination of game build, operating system, CPU, runtime, loader, execution environment, and graphics/input route with its own evidence and capability status.
_Avoid_: General game support when only one combination has been verified.

**Profile**:
An isolated set of package versions, enabled states, load order, and package configuration for a game installation.
_Avoid_: Modpack when referring to the editable local state.

**Standard launch**:
A launch through the game's normal route, with Waypoint's payload disabled or restored.
_Avoid_: Default launch.

**Mod package**:
A versioned installable game extension identified by package ID and provenance.
_Avoid_: Mod when the package artifact and its installed state need to be distinguished.

**Catalog source**:
A user-approved remote or local origin that publishes package metadata.
_Avoid_: Trusted catalog unless Waypoint has verified a specific trust property.

**Ownership record**:
Waypoint's record of the exact files it installed or replaced and the backups available for restoration.
_Avoid_: Managed files when the ownership evidence is meant.

**Operation**:
A user-requested action with a visible lifecycle, result, and recovery state.
_Avoid_: Task when referring to a durable install, update, launch, or recovery action.

## Runtime concepts

**Adapter**:
A game/build-specific integration that declares the supported load route and capabilities for one or more support cells.
_Avoid_: Universal injector.

**Payload**:
Waypoint-owned code loaded into a supported game's process by a verified adapter.
_Avoid_: Manager when referring to code running inside the game.

**Game menu**:
The in-game interface drawn through the game's verified graphics and input integration.
_Avoid_: Desktop UI when referring to the in-game surface.
