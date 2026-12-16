# Game adapter contract

**Status:** Proposed (shared capability and handshake types in `crates/compatibility` and `crates/application`, plus manager-layer deployment and inspection building blocks in `crates/packages` and `crates/discovery`, exist in source; zero concrete game adapters or runtime-verified support cells exist, and `support/compatibility.json` remains `cells: []`).

Each adapter is a versioned declaration for one game/load route. It does not turn unknown games into supported games. Use documented platform and storefront install-discovery formats with Waypoint-owned validation rules, and always show which evidence matched. Keep game identity, runtime/backend, loader presence, and mod compatibility as separate results.

## Required declaration

- Game ID and exact tested build/version evidence.
- OS version range, CPU architecture, engine/runtime backend, execution environment (`native`, `proton`, or `wine`), process namespace, graphics API, and launch route.
- Detection evidence sources and the confidence/contradiction rules used for each fact.
- Loader/payload identifiers, pinned versions, hashes/signatures, and owned files.
- Install, update, disable, remove, repair, rollback, and original game-state restoration behavior.
- Runtime-ready handshake (`RuntimeHandshake` in `crates/application`) and expected payload identity.
- Menu rendering/input integration, thread requirements, and shutdown contract.
- Supported profile/config/load-order capabilities and declared capability tiers (`AdapterCapabilities`).
- Manager-only operations supported without an in-process payload, distinct from payload-dependent capabilities.
- Test date, status label, known limitations, and diagnostic log locations.

## Runtime states

The shared `LaunchState` state machine in `crates/application` models active launch transitions:

`idle → starting-manager-route → starting-loader → waiting-for-payload → ready → running → stopping → exited | failed`

At the adapter level, pre-launch verification and staging precede launch, and unrecoverable errors move the operation to `unsupported`, `failed`, or `recovery-required`. A process launch alone does not prove the payload loaded. The manager reports Modded launch as ready only after receiving a validated `RuntimeHandshake` acknowledgement from the expected adapter/payload.

## Capability negotiation

Adapters declare two explicit capability tiers through `AdapterCapabilities` in `crates/compatibility` (all flags fail closed to `false` by default):

- **Tier 1:** `identity_verified`, `content_deployment`, and `loader_orchestration` (verifying build/runtime identity, transactional deployment/rollback, and orchestrating documented extension routes or user-installed community loaders without Waypoint-authored C#).
- **Tier 2:** `waypoint_payload_menu` (pure-Rust payload loading with in-game menu rendering, input routing, `RuntimeHandshake`, and clean shutdown).

An adapter exposes only capabilities it can enforce, such as deterministic load order, config reload, or clean unload. The UI hides or disables unsupported actions and explains why. Never infer a capability from engine family alone. See [ADR-0002](../decisions/ADR-0002-runtime-loading.md).

## Compatibility matcher

`CompatibilityManifest::check` (`crates/compatibility`) matches every required `TargetEvidence` field against one `CompatibilityCell`: `release_platform`, `game_id`, `game_build`, `os_version`, `cpu`, `runtime`, `loader`, `execution_environment`, `process_namespace`, `adapter_version`, `graphics_api`, `launch_route`, and `menu_route`. Conflicting or missing critical evidence fails closed to `Unsupported`. Manual game-path selection and read-only binary inspection are inputs to observation, not overrides.

## Open integration decision

No concrete game adapter or game-specific Rust payload route has been selected or runtime-verified (`support/compatibility.json` has `cells: []`). Follow the [loading and injection policy](loading-and-injection.md), then record an implementation and evidence in [ADR-0002](../decisions/ADR-0002-runtime-loading.md) before adding a game payload.
