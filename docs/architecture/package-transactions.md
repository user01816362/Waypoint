# Package transactions and recovery

**Status:** local ZIP review, bounded extraction, digest verification, immutable version staging, catalog artifact streaming, ownership validation, store-only uninstall, and package-store recovery review/restore are implemented in `crates/packages`. Catalog artifact plans verify the current OS/CPU package, profile pins/ignored versions, catalog conflicts, hashes, ZIP structure, and active-profile revision before adding the dependency closure to the private package store and profile. New entries start disabled. Confirmed profile update-one/update-all workflows are connected in native shells and stage verified catalog releases into the private store/profile. This is package-store staging only: no catalog or local package is copied to a game directory, no loader is installed, and modded launch remains unavailable. Profile mutations guard the full enabled dependency chain when adding or editing package state, and reject removals or load orders that would break recorded relationships. Persisted legacy profiles can still contain unresolved disabled dependencies for review, but a mutation cannot newly enable an invalid chain. Catalog details have a bounded version solver for up to 20 listed releases; it checks conflicts inside each catalog dependency closure, rejects ambiguous sources, backtracks around cyclic version choices, and reports source-cache freshness. Game compatibility and loader capabilities remain unverified. The crash journal, backups, game-directory commit/rollback, and adapter-specific loader transactions are not implemented.

## Local package import and profile references

The native shells use the versioned `desktop-ffi` command API to import a local ZIP into Waypoint's private package store and add a disabled entry to a selected profile. The FFI command is synchronous, so platform shells invoke archive review and import on worker threads. A package import does not verify game compatibility, install a loader, write game files, or make modded launch available.

1. `review-local-package` accepts an absolute `.zip` path and returns the package store's bounded archive preview: digest, compressed and uncompressed byte counts, and validated file entries. Review is read-only and returns a single-use token that expires after 15 minutes. At most 16 review tokens are retained. `cancel-local-package-review` discards an unused token when the user closes the review.
2. The UI shows the archive details and asks the user to supply a package ID and version, then explicitly confirm import.
3. `import-local-package` checks the profile revision and duplicate package ID, then consumes the review token. Archive rereading, hashing, staging, extraction, and package-tree verification run outside the shared manager-state mutex. The operation rechecks the profile revision and duplicate ID before store commit, and checks them again before saving the profile entry. If the profile became stale before store commit, the uncommitted staging directory is discarded.
4. The store commits the immutable package version outside the shared-state mutex. The profile entry is then saved using `expected_revision`; it starts disabled and records the local archive digest and original filename. If another process changes the profile after the precommit check, or profile persistence fails after the package commit, the verified package remains in private storage for reuse. Waypoint does not delete it because another profile or a restorable history revision may refer to that package version.

Profile package commands are also revision guarded:

- `list-profile-mods {profile_id}` returns the profile revision, source provenance, dependencies, enabled state, pin/ignore versions, and load-order index.
- `set-profile-mod-enabled {profile_id, package_id, enabled, expected_revision}` updates enabled state and appends/removes the package from stored order. Enabling validates the full recorded dependency chain and its stored order; disabling is rejected while an enabled package depends on the target.
- `set-profile-mod-pin` and `set-profile-mod-ignore` accept `version: null` to clear the policy.
- `set-profile-load-order {profile_id, order, expected_revision}` accepts a complete, duplicate-free ordering of enabled profile entries only when each enabled package's recorded dependencies precede it; success returns `{profile_id, revision, load_order}`. A shell must gate editing unless the selected verified adapter can enforce that order.
- `remove-profile-mod {profile_id, package_id, expected_revision, confirmed: true}` removes a profile reference and its configuration only when no other profile entry depends on it. Success returns `{profile_id, revision, package_id, removed: true, store_cleanup_status, recovery_operation: null}`; `store_cleanup_status` is `retained-profile-history` for local packages and `not-local` for catalog packages. Local package data is retained because profile history can restore an earlier revision. Catalog source data is not deleted by a profile edit.

Profile mutations only change Waypoint's profile store. They do not copy package contents into a game directory or imply that a package is safe or compatible to launch.

## Catalog artifact download

`preview-catalog-package-install` resolves against one profile revision and returns a fingerprint over the exact package closure, profile entries, action, enabled state, dependency edges, and chosen platform artifacts. The UI shows that full bounded plan and asks for confirmation. `download-catalog-package` requires the same fingerprint and revision; the core resolves again before network I/O and rejects any changed catalog data or profile. The command serializes package-store mutations, streams each HTTPS artifact into private staging with no redirects, checks the declared size and SHA-256, then uses the same ZIP review, extraction limits, ownership record, and immutable commit as local package import. Verified existing versions are reused only after a complete tree verification. The dependency closure is applied to the profile in one revision-guarded save; new packages stay disabled. If profile persistence fails after immutable package commits, the verified package copies remain available in Waypoint's store and can be reused. This flow has no game-directory side effects and cannot make a game launch modded.

## Install/update transaction

1. Resolve the selected package version, source, compatibility, dependencies, and expected file list.
2. Download into a temporary staging directory outside the game installation.
3. Verify package identity, expected hash/signature when available, size limits, archive entries, and destination ownership.
4. Reject path traversal, absolute paths, symlink escapes, unexpected file types, and writes outside the selected profile/game root.
5. Write a transaction journal and back up the files Waypoint owns or will replace.
6. Commit the staged files, verify the committed inventory, and mark the operation complete.
7. On failure, restore the previous inventory and preserve an error report. On next start, detect unfinished journals and offer the recovery action.

## Ownership and uninstall

Waypoint removes only files listed in its ownership manifest. If a file changed outside Waypoint after installation, do not overwrite or delete it silently; show a conflict and offer a backup/restore choice.

## Recovery guarantees

- The Activity screen lists abandoned Waypoint package-store operations. Users must review a path-free preview before restoring an intact interrupted uninstall or discarding incomplete staging. An interrupted uninstall is never offered for discard, and its restore action is enabled only after ownership-file verification.
- Recovery operations are confined to Waypoint's private package store. They do not recover game-directory changes or affect user saves.
- `list-package-recovery` returns at most 256 bounded manifest summaries without hashing package trees; larger stores fail closed for a review instead of returning an unbounded UI response. A listed uninstall is only a restore candidate, not yet integrity verified. `preview-package-recovery` hashes and validates the selected operation and returns up to 100 relative file names plus total count/size, a truncation flag, and stable reason codes. Native shells show at most 20 paths per confirmation.
- `discard-package-recovery {operation_id, confirmed: true}` accepts incomplete staging only. `restore-package-recovery {operation_id, confirmed: true}` accepts an interrupted uninstall only after the private-store manifest and complete file tree pass verification. Both recheck the operation at action time and serialize with package imports.
- Restoring the original game state uses the adapter's explicit ownership manifest and backup baseline.
- Recovery previews affected files before destructive operations.
- User data and save files are not part of mod-file rollback by default.
- If rollback cannot complete, mark `recovery-required`, preserve remaining backups, and provide actionable diagnostics.

## Download trust

Catalog metadata is untrusted input. Show source and author, validate declared identity, preserve hashes, and report missing signatures instead of implying verification. Do not run scripts or installers from archives inside the manager process.
