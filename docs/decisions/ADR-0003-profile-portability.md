# ADR-0003: Profile portability and synchronization

**Status:** Accepted (Implemented; amended 2026-12-16 for offline share codes and portable ZIP bundles)  
**Date:** 2026-12-10

## Context

Players need to back up, move, and share mod setups across machines without making an online account or hosted service a first-release dependency.

## Decision

Provide four offline-capable, account-free portability and synchronization mechanisms over the shared profile store:

1. **Local JSON profile archives:** schema-versioned metadata export and preview-before-commit import (`export-profile`, `preview-profile-import`, `commit-profile-import`) with explicit ID-collision handling and scope remapping.
2. **Portable profile ZIP bundles (`crates/packages/src/bundle.rs`):** atomic archive export and digest-verified preview/import (`export-profile-bundle`, `preview-profile-bundle`, `import-profile-bundle`) packaging profile metadata, an ownership index, and up to 128 selected local packages within a 1 GiB archive limit, compatible with filesystems lacking hard-link support and excluding game folders and player saves.
3. **Serverless offline share codes (`crates/profiles/src/share_code.rs`):** deterministic `waypoint-profile:v1:<base64url(deflated-zip-profile.json)>` codes (`export-profile-code`, `preview-profile-code`, `commit-profile-code`) capped at 128 KiB encoded and 512 KiB decompressed, carrying profile metadata only and requiring zero catalog-service or cloud infrastructure.
4. **Lock-guarded folder synchronization:** optional sync through a user-selected directory (`sync-profile-folder`, `resolve-profile-folder-sync`) with revision tracking and preserved conflict copies; never use silent last-write-wins.

## Consequences

- Users can back up, transfer, share, and sync profiles completely offline and without an account or hosted backend.
- Share codes and JSON archives carry profile metadata only, while portable ZIP bundles carry explicitly selected local packages; neither sync folders nor archives include credentials or game saves.
- All import paths require schema validation, size bounds, collision review, and safe target-scope remapping before committing changes.
- A hosted account/cloud service remains outside the first release.

See [profile ownership and installation scope](../architecture/profile-scope.md) for the full command contract and target-remapping rules.

## Revisit when

The product has an explicit service owner, privacy model, account recovery plan, and user demand that cannot be served by local archives, portable ZIP bundles, offline share codes, and user-managed sync folders.
