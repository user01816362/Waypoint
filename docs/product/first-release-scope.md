# First-release scope

**Status:** proposed. The complete user-visible first-release checklist is [FEATURES.md](../../FEATURES.md). All accepted features are intended to ship together in the first release; there is no later-features list.

## Product definition

Waypoint is a cross-platform Rust desktop mod manager with optional, separately verified game-specific runtime integrations and in-game menus. The manager handles discovery, catalogs, profiles, mod files, launch, updates, recovery, and diagnostics. Each supported game adapter and Rust payload handles only that game's verified runtime and menu integration.

## User constraints

- No C# authored or bundled as Waypoint code.
- Use operating-system-native desktop controls.
- Use actual OS controls in the desktop manager.
- Keep the game-side menu separate from the desktop window and render it through the selected game's graphics/input integration.
- Keep general-purpose runtime instrumentation out of the player-facing release.
- Do not promise universal Unity, cross-engine, or arbitrary-process support.

## Game and storefront scope

Waypoint is a general-purpose manager. It must not assume one game's executable, runtime, content layout, storefront, or loading method. Discovery providers supply installation observations; game-specific adapters establish identity, compatibility, install layout, launch behavior, and runtime support. Each adapter is versioned and independently verified. A store listing or selected folder is never sufficient evidence of mod support.

Profiles are scoped to a registered installation until a verified game identity allows safe game-wide sharing. Profiles migrated from the older global store remain Unassigned; the manager never silently associates them with whichever installation is currently selected.

## First-release promise

Ship a complete manager flow and a Rust menu integration for each advertised support cell: discover → verify → create/select profile → inspect packages → install transactionally → launch → receive payload-ready confirmation → use menu → exit cleanly → recover or restore.

The same flow must pass on every game-build × OS × CPU × runtime × loader cell listed as supported. A successful compile or CI package is not runtime proof.

## Release blocker

No universal payload route can cover every game, runtime, storefront, and operating system. Do not release a modded path for a game/build/platform cell until its adapter proves loading, readiness, menu rendering/input, clean shutdown, and recovery under normal user permissions. If a route works only for some cells, list only those verified cells as supported.

## Explicit exclusions

- General-purpose process instrumentation as a shipped backend.
- Anti-cheat/DRM/signing/SIP/permission bypass; stealth or undetected modes.
- Arbitrary scanning or injection of running processes.
- A claim to support every Unity game, every engine, or every platform build.
- Hosted accounts/cloud service, social features, marketplace upload hosting, arbitrary scripts run by the manager, telemetry by default, or game-save editing.
- Managed application or payload code and browser-based desktop UI.

These exclusions define Waypoint's first release. They are not a promise to add the excluded features later.
