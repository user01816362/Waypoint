# ADR-0002: Game runtime and payload loading

**Status:** Proposed (two-tier capability contract in `waypoint-compatibility` and `waypoint-application`, plus reusable manager-layer deployment and read-only inspection in `waypoint-packages` and `waypoint-discovery`, exist in source; `support/compatibility.json` remains `cells: []` pending runtime-verified adapter evidence)  
**Date:** 2026-12-15

## Context

Waypoint requires Rust for Waypoint-authored game-side code and excludes general-purpose process instrumentation from its player-facing product. Unity Mono and IL2CPP have separate runtime paths. Mod managers, managed plugin frameworks, bootstrap loaders, and process instrumentation libraries solve distinct problems; none of their platform matrices alone establishes a universal Rust game payload route. No universal cross-OS Rust payload loading route has been demonstrated across Windows, macOS, and Linux under normal user permissions.

## Decision

Do not select or ship a generic injector. Implement manager workflows and documented detection rules inside Waypoint adapters; do not depend on undocumented APIs or require another manager app. Build a game-specific loader adapter only after an exact game/build/OS/CPU/runtime/graphics path is source-reviewed and runtime-verified.

Separate adapter support into two explicit, independently verifiable capability tiers in `CompatibilityCell.capabilities` (`crates/compatibility`):

```mermaid
flowchart LR
    accTitle: Two-tier game adapter capability model
    accDescr: Read-only identity verification branches into Tier 1 content deployment and loader orchestration, and Tier 2 pure-Rust payload and in-game menu integration.
    ID["Read-Only Identity Adapter"] --> T1["Tier 1: Content Deployment & Loader Orchestration"]
    ID --> T2["Tier 2: Waypoint Pure-Rust Payload & In-Game Menu"]
    T1 --> T1D["Transactional game-dir staging, journal, vanilla rollback, real config editing"]
    T2 --> T2D["Pure-Rust cdylib bootstrap, Mono/IL2CPP C interop, candidate overlay renderer (e.g., egui), IPC handshake"]
```

- **Tier 1 (`identity_verified`, `content_deployment`, `loader_orchestration`):** verifies executable/build/runtime identity, deploys mods transactionally with backups and rollback, edits native mod config files, and launches documented extension routes or user-installed external community loaders without Waypoint authoring C# code.
- **Tier 2 (`waypoint_payload_menu`):** loads Waypoint's pure-Rust payload (`cdylib` proxy/preload + Mono/IL2CPP C interop) and renders an in-game menu using a proposed Rust renderer (e.g., `egui`) with versioned IPC readiness acknowledgement (`RuntimeHandshake` in `crates/application`), clean shutdown, and rollback evidence. See [loading and injection boundary](../architecture/loading-and-injection.md).

If a route requires managed Waypoint project code, general-purpose process instrumentation, security bypass, or unsupported process permissions (such as bypassing macOS SIP or Hardened Runtime), it does not meet product constraints. Mark that exact OS/arch cell unsupported instead of blocking unrelated verified cells or silently weakening constraints.

## Consequences

- Modded launch for each game/build/platform cell is blocked until a verified adapter passes its target tier gate: Tier 1 requires verified identity, transactional deployment/rollback, and documented extension or user-installed external community loader orchestration (with zero Waypoint-authored C# code); Tier 2 additionally requires a pure-Rust `cdylib` payload, in-game menu, `RuntimeHandshake`, and clean shutdown.
- Manager, profile, package, and optional user-confirmed game-folder deployment work can proceed independently, but the product must not be marketed as a working modded launcher or in-game mod menu before runtime verification passes and `support/compatibility.json` records verified cells.
- Unity Mono and IL2CPP require separate declarations and evidence.
- Game detection and read-only binary inspection are separate from runtime/loader compatibility. Discovering an install does not grant permission to load a payload.
- No claim of fastest or universal injection is allowed without comparable measurements and explicit target scope.

## Revisit when

An authorized prototype demonstrates a complete Tier 1 or Tier 2 adapter flow (including, for Tier 2, pure-Rust payload loading, `RuntimeHandshake`, and in-game menu rendering) on a selected game build under normal user permissions, with no Waypoint-authored C# code and no anti-cheat, DRM, or OS-protection bypass.
