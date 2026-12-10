# ADR-0002: Game runtime and payload loading

**Status:** proposed; blocked on native Rust integration evidence  
**Date:** 2026-12-10

## Context

Waypoint requires Rust game-side code and excludes C# and Frida from its player-facing product. Unity Mono and IL2CPP have different runtime paths. Reviewed managers such as Cogfly, Gale, r2modman, and Needlelight orchestrate profiles, packages, loader setup, and launch; they do not supply a universal Rust injector. BepInEx/Doorstop provide managed plugin/bootstrap paths. Frida Core and its Rust wrapper provide instrumentation primitives, but not Unity APIs or a finished mod loader. No reviewed source proves a Waypoint Rust payload path across the three desktop OSes.

## Decision

Do not select or ship a generic injector. Reimplement compatible public manager workflows and documented detection rules inside Waypoint adapters; do not depend on undocumented APIs or require another manager app. Build a game-specific loader adapter only after an exact game/build/OS/CPU/runtime/graphics path is source-reviewed and runtime-verified. Keep Frida out of the player release. A support entry requires payload readiness, menu render/input, clean shutdown, and rollback evidence. See [loading and injection boundary](../architecture/loading-and-injection.md).

If a route requires C# code, Frida in the player app, security bypass, or unsupported process permissions, it does not meet the current product constraints. Mark the cell unsupported instead of silently changing the requirement.

## Consequences

- The first modded release is blocked until a valid Rust-only adapter is demonstrated.
- Manager/profile/package work can proceed independently, but the product must not be marketed as a working in-game mod menu before the gate passes.
- Unity Mono and IL2CPP require separate declarations and evidence.
- Game detection is separate from runtime/loader compatibility. Discovering an install does not grant permission to load a payload.
- No claim of fastest or universal injection is allowed without comparable measurements and explicit target scope.

## Revisit when

An authorized prototype demonstrates the complete Rust-only loading and menu flow on the selected game build under normal user permissions, with no anti-cheat/DRM or OS-protection bypass.
