# ADR-0004: Scope profiles to installations until game identity is verified

**Status:** accepted

## Decision

Profiles use an explicit target: Unassigned, Installation, or Game. Installation scope is the safe target for a general manager while identity is unknown. Game scope is accepted only after an adapter validates canonical game identity. Each target stores its own active profile. Legacy profiles and their global active selection migrate to Unassigned.

Changing ownership is a revisioned, confirmed operation. Display names and storefront product IDs do not determine whether profiles can be shared.

## Consequences

- Profiles for separate installations cannot silently become active for each other.
- The same visible profile name can be used under different installations.
- Old profiles remain editable and exportable but may need explicit assignment or copying.
- Runtime compatibility remains a separate evidence gate.

See [profile ownership and installation scope](../architecture/profile-scope.md) for the storage and command contract.
