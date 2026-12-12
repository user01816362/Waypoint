# ADR-0002: Game runtime and payload loading

**Status:** proposed; blocked on native Rust integration evidence  
**Date:** 2026-12-10

## Context

Waypoint requires Rust game-side code and does not include general-purpose instrumentation in its player-facing product. Unity Mono and IL2CPP have different runtime paths. Mod managers, managed plugin frameworks, bootstrap loaders, and process instrumentation solve distinct problems; none of their platform matrices alone establishes a universal Rust game payload route. No reviewed source proves a Waypoint Rust payload path across the three desktop OSes.

## Decision

Do not select or ship a generic injector. Implement manager workflows and documented detection rules inside Waypoint adapters; do not depend on undocumented APIs or require another manager app. Build a game-specific loader adapter only after an exact game/build/OS/CPU/runtime/graphics path is source-reviewed and runtime-verified. A support entry requires payload readiness, menu render/input, clean shutdown, and rollback evidence. See [loading and injection boundary](../architecture/loading-and-injection.md).

If a route requires managed project code, general-purpose process instrumentation, security bypass, or unsupported process permissions, it does not meet the current product constraints. Mark the cell unsupported instead of silently changing the requirement.

## Consequences

- Modded launch for each game/build/platform cell is blocked until a valid Rust-only adapter is demonstrated.
- Manager/profile/package work can proceed independently, but the product must not be marketed as a working in-game mod menu before the gate passes.
- Unity Mono and IL2CPP require separate declarations and evidence.
- Game detection is separate from runtime/loader compatibility. Discovering an install does not grant permission to load a payload.
- No claim of fastest or universal injection is allowed without comparable measurements and explicit target scope.

## Revisit when

An authorized prototype demonstrates the complete Rust-only loading and menu flow on a selected game build under normal user permissions, with no anti-cheat/DRM or OS-protection bypass.
