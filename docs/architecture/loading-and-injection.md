# Game loading and injection boundary

**Status:** proposed policy. No Waypoint game loader or payload route is verified.

## Terms and responsibilities

| Component | Responsibility |
|---|---|
| Manager | Discovers known game installs, manages packages/profiles, reviews changes, launches an adapter, and presents diagnostics |
| Loader/bootstrap | Loads a payload through a documented game/runtime-specific path |
| Game adapter | Declares exact game/build/runtime/platform support, files, launch route, capabilities, and lifecycle |
| Rust payload | Runs game-side behavior for its declared adapter and reports lifecycle/readiness |
| In-game menu | Presents menu state through the selected game's graphics and input integration |

“Unity” alone is insufficient to choose a loader. Mono and IL2CPP are separate runtime paths; OS, CPU architecture, game build, graphics API, launch method, security policy, and loader version are also compatibility inputs.

## Evidence from reviewed projects

- Cogfly, Gale, r2modman, and Needlelight are manager/workflow references. They manage profiles, packages, loaders, or launch parameters; they do not establish a universal Rust injector.
- BepInEx provides a Unity plugin ecosystem and lifecycle, but its Unity plugin path is managed. Doorstop bootstraps managed assemblies. These are useful references when managed plugins are acceptable, but do not satisfy Waypoint's Rust-only payload requirement.
- ZyMono and Zyringe demonstrate platform/runtime probing and route selection, but their inspected stacks include Tauri/WebView and C#/C/native components, and their support is platform-limited.
- Frida Core and `hook-inject` provide instrumentation primitives, not Unity object access, game APIs, package management, or a finished player mod loader. Frida is excluded from Waypoint's player release.
- `mono-rt` and `doctor-ferris` do not establish a complete, verified three-OS player loader for Waypoint.

These findings reflect the research snapshot dated 2026-12-10. Recheck current upstream releases and implementation before a runtime decision; source reviews are not Waypoint compatibility tests.

## Adapter selection policy

1. Prefer a documented game extension route or existing loader only if it loads Waypoint's Rust payload without C# project code and passes the exact support-cell gate.
2. Otherwise evaluate a game-specific native route as a separate engineering prototype. Establish target runtime, supported load point, required permissions, thread/runtime rules, graphics/input path, and shutdown behavior before writing a production adapter.
3. Keep Mono and IL2CPP implementations separate. Do not use a loader's platform matrix as proof for Waypoint.
4. Do not provide raw attach/manual-map/thread-hijack fallback for unknown or incompatible targets. Do not bypass anti-cheat, DRM, code signing, SIP, protected processes, or OS permissions.
5. If no route works under normal user-authorized settings, mark that exact cell unsupported. Reduce advertised support or block the modded release; do not silently change the no-C# requirement.

## Lifecycle contract

The adapter declares payload identity/version, expected game/build evidence, initialization point, runtime-ready condition, supported capabilities, shutdown request, and process-exit behavior. Track these states independently:

`unknown → verified → staged → launched → payload-ready → running → shutting-down → exited`

Errors transition to `unsupported`, `failed`, or `recovery-required` with a stable error code and diagnostics. Process launch is not payload readiness. Report Modded as ready only after a versioned acknowledgement from the expected adapter/payload. Do not promise hot-unload unless a specific payload has a tested shutdown contract.

## Release gate

For each game/build × OS × CPU × runtime × loader cell, demonstrate under normal permissions:

- Rust payload loading through the declared route with no C# or Frida in the player artifact.
- Correct game/runtime identity and readiness before game API access.
- Stable menu rendering/input through the selected graphics and input path.
- Clean game exit and explicit failure reporting.
- Manager-owned install, update, disable, remove, backup, and recovery behavior.

Build/CI coverage is not runtime evidence. A cell remains unsupported until this end-to-end flow passes on the actual game build.
