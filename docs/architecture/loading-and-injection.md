# Game loading and injection boundary

**Status:** Proposed (no Waypoint game loader, adapter, or payload route is runtime-verified; `support/compatibility.json` remains `cells: []`). Manager-layer file deployment ([package transactions and recovery](package-transactions.md)) and read-only binary inspection ([game installation discovery](game-discovery.md)) operate strictly outside the game process and never satisfy this runtime gate.

## Terms and responsibilities

| Component | Responsibility |
|---|---|
| Manager | Discovers known game installs, manages packages/profiles, reviews changes, launches a verified adapter, and presents diagnostics |
| Loader/bootstrap | Loads a payload through a documented game/runtime-specific path |
| Game adapter | Declares exact game/build/runtime/platform support, capability tiers, files, launch route, and lifecycle |
| Rust payload | Runs game-side behavior for its declared Tier 2 adapter and reports lifecycle/readiness |
| In-game menu | Presents menu state through the selected game's graphics and input integration |

“Unity” alone is insufficient to choose a loader. Mono and IL2CPP are separate runtime paths; OS, CPU architecture, game build, execution environment (native vs Proton/Wine), process namespace, graphics API, launch method, security policy, and loader version are also compatibility inputs.

## Evidence limits

Mod managers, managed plugin frameworks, runtime bootstraps, process instrumentation libraries, and Rust runtime bindings solve distinct problems; a build matrix or claimed operating-system list does not establish a complete Waypoint integration. Recheck current sources before a runtime decision. Source reviews and compilation checks are not Waypoint compatibility tests.

## Adapter selection policy

Waypoint separates runtime integration into two independently verifiable capability tiers declared in `AdapterCapabilities` (`crates/compatibility`) and detailed in [ADR-0002](../decisions/ADR-0002-runtime-loading.md):

1. **Tier 1 (identity, deployment, and loader orchestration):** verify executable/build/runtime identity, apply transactional deployment and vanilla rollback, and orchestrate a documented game extension route or a user-installed external community loader without Waypoint authoring any C# code.
2. **Tier 2 (Waypoint pure-Rust payload and in-game menu):** load a pure-Rust `cdylib` payload through a verified native route (evaluated as a separate engineering prototype for target runtime, load point, permissions, thread/runtime rules, graphics/input path, and shutdown behavior), emit a validated `RuntimeHandshake`, render the in-game menu, and exit cleanly.
3. Keep Unity Mono and IL2CPP implementations separate. Do not use a loader's platform matrix as proof for Waypoint.
4. Do not provide raw attach, manual-map, or thread-hijack fallback for unknown or incompatible targets. Do not bypass anti-cheat, DRM, code signing, system integrity controls, protected processes, or OS permissions.
5. If no route works under normal user-authorized settings, mark that exact cell unsupported. Reduce advertised support or block the modded release; do not silently change the no-Waypoint-C# requirement.

## Lifecycle contract

The adapter declares payload identity/version, expected game/build evidence, initialization point, runtime-ready condition, supported capabilities, shutdown request, and process-exit behavior. Track active launch transitions independently using `LaunchState` in `crates/application`:

`idle → starting-manager-route → starting-loader → waiting-for-payload → ready → running → stopping → exited | failed`

Errors transition to `unsupported`, `failed`, or `recovery-required` with a stable error code and diagnostics. Process launch is not payload readiness. Report Modded as ready only after receiving a validated versioned `RuntimeHandshake` (`crates/application`) from the expected adapter/payload. Do not promise hot-unload unless a specific payload has a tested shutdown contract.

## Release gate

For each game/build × OS × CPU × runtime × loader cell, demonstrate under normal permissions:

- **Tier 1 cells:** verified game/build/runtime identity, manager-owned transactional deployment/backup/vanilla restore on the actual game build, and documented extension or user-installed community loader orchestration without Waypoint-authored C# code.
- **Tier 2 cells:** all Tier 1 guarantees plus pure-Rust `cdylib` payload loading without general-purpose instrumentation in the player artifact, validated `RuntimeHandshake` readiness before game API access, stable menu rendering and input through the selected graphics and input path, and clean game exit with explicit failure reporting.

While the reusable manager-owned transactional deployment, backup, and vanilla-restore engine exists in `crates/packages/src/deploy.rs`, build/CI coverage and manager-layer file operations are not runtime evidence. A cell remains unsupported until the end-to-end flow passes on the actual game build and is recorded in `support/compatibility.json`.

## Related documents

- [ADR-0002: game runtime and payload loading](../decisions/ADR-0002-runtime-loading.md)
- [Game adapter contract](game-adapter-contract.md)
- [Package transactions and recovery](package-transactions.md)
