# First-release scope

**Status:** proposed. The complete user-visible first-release checklist is [FEATURES.md](../../FEATURES.md). All accepted features are intended to ship together in the first release; there is no later-features list.

## Product definition

Waypoint is a cross-platform Rust desktop mod manager and a separate game-specific in-game menu. The manager handles discovery, catalogs, profiles, mod files, launch, updates, recovery, and diagnostics. A game adapter and Rust payload handle one verified game's runtime and menu integration.

## User constraints

- No C# authored or bundled as Waypoint code.
- No HTML, WebView, Tauri, or local web UI server in the manager.
- Use actual OS controls in the desktop manager.
- Keep the game-side menu separate from the desktop window and render it through the selected game's graphics/input integration.
- Keep Frida out of the player-facing release.
- Do not promise universal Unity, cross-engine, or arbitrary-process support.

## Initial game assumption

Hollow Knight: Silksong is the initial candidate from the prior research. Before this becomes an accepted product requirement, record the exact game version, runtime backend, OS/CPU targets, graphics API, and permitted load route. If those facts cannot be verified, the game remains unsupported.

The reviewed Silksong manager examples rely on managed loader paths. They do not prove a Rust-only in-game payload path. The no-C# requirement therefore creates a release blocker, not an assumed implementation detail.

## First-release promise

Ship a complete manager flow and one game-specific Rust menu for each advertised support cell: discover → verify → create/select profile → inspect packages → install transactionally → launch → receive payload-ready confirmation → use menu → exit cleanly → recover or restore.

The same flow must pass on every game-build × OS × CPU × runtime × loader cell listed as supported. A successful compile or CI package is not runtime proof.

## Release blocker

No reviewed source establishes a tested native Rust payload route for the initial Unity target across Windows, macOS, and Linux. Do not release the modded path until a selected Rust-only adapter proves loading, readiness, menu rendering/input, clean shutdown, and recovery under normal user permissions. If the route only works on some platforms, list only those verified cells as supported.

## Explicit exclusions

- Frida or generic live process injection as a shipped backend.
- Anti-cheat/DRM/signing/SIP/permission bypass; stealth or undetected modes.
- Arbitrary scanning or injection of running processes.
- A claim to support every Unity game, every engine, or every platform build.
- Hosted accounts/cloud service, social features, marketplace upload hosting, arbitrary scripts run by the manager, telemetry by default, or game-save editing.
- C# application or payload code and browser-based desktop UI.

These exclusions define Waypoint's first release. They are not a promise to add the excluded features later.
