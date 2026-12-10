# Game adapter contract

**Status:** proposed interface contract. No loader or adapter is selected yet.

Each adapter is a versioned declaration for one game/load route. It does not turn unknown games into supported games. Reuse documented launcher/install discovery patterns from reviewed projects, but implement Waypoint-owned rules and show which evidence matched. Keep game identity, runtime/backend, loader presence, and mod compatibility as separate results.

## Required declaration

- Game ID and exact tested build/version evidence.
- OS version range, CPU architecture, engine/runtime backend, graphics API, and launch type.
- Detection evidence sources and the confidence/contradiction rules used for each fact.
- Loader/payload identifiers, pinned versions, hashes/signatures, and owned files.
- Install, update, disable, remove, repair, rollback, and original game-state restoration behavior.
- Runtime-ready handshake and expected payload identity.
- Menu rendering/input integration, thread requirements, and shutdown contract.
- Supported profile/config/load-order capabilities.
- Manager-only operations supported without an in-process payload, distinct from payload-dependent capabilities.
- Test date, status label, known limitations, and diagnostic log locations.

## Runtime states

`unknown → verified → staged → launched → payload-ready → running → shutting-down → exited`

Failures move to `unsupported`, `failed`, or `recovery-required`. A process launch alone does not prove the payload loaded. The manager reports Modded launch as ready only after the expected adapter/payload acknowledgement.

## Capability negotiation

The adapter exposes only capabilities it can enforce, such as deterministic load order, config reload, or clean unload. The UI hides or disables unsupported actions and explains why. Never infer a capability from engine family alone.

## Compatibility matcher

Match game identity, build, architecture, runtime, loader, and platform against one compatibility record. Conflicting or missing critical evidence fails closed. Manual game-path selection is an input to matching, not an override.

## Open integration decision

The current research does not verify a Rust-only Unity game-load route for Waypoint's initial candidate. Follow the [loading and injection policy](loading-and-injection.md), then record a selected implementation and evidence in [ADR-0002](../decisions/ADR-0002-runtime-loading.md) before adding a game payload.
