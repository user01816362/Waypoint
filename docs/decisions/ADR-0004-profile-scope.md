# ADR-0004: Scope profiles to installations until game identity is verified

**Status:** Accepted (Implemented)  
**Date:** 2026-12-10

## Decision

Profiles use an explicit target: `Unassigned`, `Installation`, or `Game`. User-facing desktop shells label profiles as **Presets**, while domain models, storage files, and FFI commands retain `profile`. Installation scope is the safe target for a general manager while game identity is unknown. `Game` scope is accepted only after an adapter validates canonical game identity (`identity_status: "game-validated"` with recorded `identity_adapter` provenance). Each target stores its own active profile. Legacy profiles and their global active selection migrate to `Unassigned`.

Changing ownership is a revisioned, confirmed operation. Display names and storefront product IDs do not determine whether profiles can be shared.

## Consequences

- Profiles for separate installations cannot silently become active for each other.
- The same visible profile name can be used under different installations.
- `Unassigned` profiles remain editable and exportable but cannot be deployed directly to a game installation until explicitly assigned to a valid local target.
- Importing a JSON archive, offline share code, or portable ZIP bundle remaps missing installation targets or unverified `Game` targets safely to the active local scope (or `Unassigned`) during preview, and rejects explicit `Game` targets on commit unless a matching locally verified `GameValidated` installation is present.
- Runtime compatibility remains a separate evidence gate (`support/compatibility.json` remains `cells: []`).

See [profile ownership and installation scope](../architecture/profile-scope.md) for the storage and command contract.
