# ADR-0002: Game runtime and payload loading

**Status:** proposed; two-tier capability contract added in `waypoint-compatibility` and `waypoint-application`, pending runtime-verified adapter evidence  
**Date:** 2026-12-15

## Context

Waypoint requires Rust game-side code and does not include general-purpose instrumentation in its player-facing product. Unity Mono and IL2CPP have different runtime paths. Mod managers, managed plugin frameworks, bootstrap loaders, and process instrumentation solve distinct problems; none of their platform matrices alone establishes a universal Rust game payload route. No reviewed source proves a Waypoint Rust payload path across the three desktop OSes.

## Decision

Do not select or ship a generic injector. Implement manager workflows and documented detection rules inside Waypoint adapters; do not depend on undocumented APIs or require another manager app. Build a game-specific loader adapter only after an exact game/build/OS/CPU/runtime/graphics path is source-reviewed and runtime-verified.

Separate adapter support into two explicit, independently verifiable capability tiers in `CompatibilityCell.capabilities` (`crates/compatibility`):

```mermaid
flowchart LR
    ID["Read-Only Identity Adapter"] --> T1["Tier 1: Content Deployment & Loader Orchestration"]
    ID --> T2["Tier 2: Waypoint Pure-Rust Payload & In-Game Menu"]
    T1 --> T1D["Transactional game-dir staging, journal, vanilla rollback, real config editing"]
    T2 --> T2D["Pure-Rust cdylib bootstrap, Mono/IL2CPP C interop, egui overlay, IPC handshake"]
```

- **Tier 1 (`identity_verified`, `content_deployment`, `loader_orchestration`):** verifies executable/build/runtime identity, deploys mods transactionally with backups and rollback, edits native mod config files, and launches documented extension routes or user-installed external community loaders without Waypoint authoring C# code.
- **Tier 2 (`waypoint_payload_menu`):** loads Waypoint's pure-Rust payload (`cdylib` proxy/preload + Mono/IL2CPP C interop) and renders an in-game `egui` menu with versioned IPC readiness acknowledgement (`RuntimeHandshake` in `crates/application`), clean shutdown, and rollback evidence. See [loading and injection boundary](../architecture/loading-and-injection.md).

If a route requires managed Waypoint project code, general-purpose process instrumentation, security bypass, or unsupported process permissions (such as bypassing macOS SIP or Hardened Runtime), it does not meet product constraints. Mark that exact OS/arch cell unsupported instead of blocking unrelated verified cells or silently weakening constraints.

## Consequences

- Modded launch for each game/build/platform cell is blocked until a valid Rust-only adapter is demonstrated.
- Manager/profile/package work can proceed independently, but the product must not be marketed as a working in-game mod menu before the gate passes.
- Unity Mono and IL2CPP require separate declarations and evidence.
- Game detection is separate from runtime/loader compatibility. Discovering an install does not grant permission to load a payload.
- No claim of fastest or universal injection is allowed without comparable measurements and explicit target scope.

## Revisit when

An authorized prototype demonstrates the complete Rust-only loading and menu flow on a selected game build under normal user permissions, with no anti-cheat/DRM or OS-protection bypass.
