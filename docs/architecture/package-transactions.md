# Package transactions and recovery

**Status:** Implemented (private package store, local/catalog staging, profile mod lifecycle, storage cleanup, and optional user-confirmed transactional game-folder deployment/vanilla restore in source; adapter-specific loader transactions and runtime-verified modded launch remain unimplemented).

Local archive/library review, bounded extraction, digest verification, immutable version staging, catalog artifact streaming, ownership validation, store-only uninstall, private-store cleanup, package-store recovery review/restore, and an optional user-confirmed deployment/vanilla-restore engine are implemented in `crates/packages` and `crates/desktop-ffi`. Profile mutations guard the full enabled dependency chain when adding or editing package state and reject removals or load orders that would break recorded relationships; persisted legacy profiles can still contain unresolved disabled dependencies for review, but a mutation cannot newly enable an invalid chain. Game compatibility and loader capabilities remain unverified (`support/compatibility.json` has `cells: []`), and adapter-specific loader transactions remain unimplemented.

## Local package import and profile references

The native shells use the versioned `desktop-ffi` command API to import a local `.zip`, `.dll`, `.dylib`, or `.so` file into Waypoint's private package store and add a disabled entry to a selected profile. The FFI command is synchronous, so platform shells invoke archive review and import on worker threads. A local package import does not verify game compatibility, install a loader, write game files, or make modded launch available.

1. `review-local-package` accepts an absolute `.zip`, `.dll`, `.dylib`, or `.so` path and returns the package store's bounded preview: digest, compressed and uncompressed byte counts, validated file entries, and editable manifest-derived `suggestions` (`package_id`, `version`, and `details` extracted from a single `manifest.json` when present, or filename fallback). Review is read-only and returns a single-use token that expires after 15 minutes. At most 16 review tokens are retained. `cancel-local-package-review` discards an unused token when the user closes the review.
2. The UI shows the preview details and pre-fills the editable suggestions, asking the user to confirm the package ID and version before importing.
3. `import-local-package` checks the profile revision and duplicate package ID, then consumes the review token. File rereading, hashing, staging, extraction, and package-tree verification run outside the shared manager-state mutex. The operation rechecks the profile revision and duplicate ID before store commit, and checks them again before saving the profile entry. If the profile became stale before store commit, the uncommitted staging directory is discarded.
4. The store commits the immutable package version outside the shared-state mutex. The profile entry is then saved using `expected_revision`; it starts disabled and records the local archive digest and original filename. If another process changes the profile after the precommit check, or profile persistence fails after the package commit, the verified package remains in private storage for reuse. Waypoint does not delete it because another profile or a restorable history revision may refer to that package version.

Profile package, health, and storage-cleanup commands are revision guarded where they mutate state:

- `list-profile-mods {profile_id}` returns the profile `revision`, `load_order`, SHA-256 `file_conflicts`, and per-mod records including `source` provenance, `dependencies`, `enabled` state, `pinned_version`, `ignored_version`, `load_order_index`, `has_config_override`, `config_json`, `conflict_count`, `conflicting_packages`, and `update_candidate`.
- `preview-mod-toggle {profile_id, package_id, enabled}` computes dependencies to enable, missing dependencies, and dependants to disable before applying a change.
- `set-profile-mod-enabled {profile_id, package_id, enabled, expected_revision, cascade}` updates enabled state (optionally cascading dependencies or dependants when `cascade: true`) and updates stored load order. Enabling validates the full recorded dependency chain and its stored order; disabling without cascade is rejected while an enabled package depends on the target.
- `set-all-profile-mods-enabled {profile_id, enabled, expected_revision}` and `bulk-profile-mods {profile_id, action, package_ids, expected_revision, cascade, confirmed}` apply atomic profile-wide or multi-selected enable, disable, or remove operations (removals require `confirmed: true`).
- `analyze-profile-health {profile_id}` reports missing or disabled dependencies, non-identical SHA-256 file conflicts, missing/corrupt local package files, available catalog updates, and unassigned profile scope.
- `set-profile-mod-pin` and `set-profile-mod-ignore` accept `version: null` to clear the policy.
- `set-profile-load-order {profile_id, order, expected_revision}` and `reorder-profile-mod {profile_id, package_id, target_index, expected_revision}` reorder enabled profile entries only when every enabled package's recorded dependencies precede it. Load order governs SHA-256 file-conflict precedence (later entries win) and transactional game-folder deployment order; in-process loader ordering still requires a runtime-verified game adapter.
- `remove-profile-mod {profile_id, package_id, expected_revision, confirmed: true}` removes a profile reference and its configuration only when no other profile entry depends on it. Success returns `{profile_id, revision, package_id, removed: true, store_cleanup_status, recovery_operation: null}`; `store_cleanup_status` is `retained-profile-history` for local packages and `not-local` for catalog packages.
- `list-unused-packages {include_history_retained}` scans Waypoint's private package store for versions unreferenced by any active profile (optionally including versions retained only by profile revision history), and `prune-unused-packages {packages, include_history_retained, confirmed: true}` removes confirmed unused versions safely through ownership-checked uninstall.

Profile mutations and store cleanup change only Waypoint's private storage and profile state. They never modify game files or imply that a package is compatible to launch.

## Catalog artifact download

`preview-catalog-package-install` resolves against one profile revision and returns a fingerprint over the exact package closure, profile entries, action, enabled state, dependency edges, and chosen platform artifacts. The UI shows that full bounded plan and asks for confirmation. `download-catalog-package` requires the same fingerprint and revision; the core resolves again before network I/O and rejects any changed catalog data or profile.

Downloads run outside the package-import lock using Waypoint's post-DNS SSRF-hardened HTTPS client: redirects are disabled by default and restricted to host-family allowlists (up to 3 hops) only for approved Thunderstore and GitHub Releases download hosts (see [catalog sources and cached metadata](catalogs.md)). `waypoint-v1` catalogs require a declared artifact SHA-256, while `thunderstore-v1` catalogs enforce declared byte counts and ZIP validation limits and compute per-file SHA-256 hashes during staging. After streaming, the store uses the same ZIP review, extraction limits, ownership record, and immutable commit as local package import. Verified existing versions are reused only after a complete tree verification. The dependency closure is applied to the profile in one revision-guarded save: new standalone installs start disabled, while existing enabled state, version policies, and newly required dependencies of already-enabled packages being updated are preserved or enabled. If profile persistence fails after immutable package commits, the verified package copies remain available in Waypoint's store for reuse. This flow has no game-directory side effects and cannot make a game launch modded.

## Game-folder deployment and vanilla restore

When a player explicitly triggers game-folder deployment for an installation-scoped profile, Waypoint composes enabled packages in load order using `PackageLayout` (`crates/packages/src/layout.rs`) and applies changes through `DeploymentEngine` (`crates/packages/src/deploy.rs`):

- **Layout normalization (`PackageLayout`):** distinguishes verbatim archives from Thunderstore, BepInEx (`BepInExPack*`, `BepInEx/{plugins,patchers,monomod,config,core}`), and MelonLoader (`MelonLoader/`, `Mods/`, `UserLibs/`, `UserData/`, `Plugins/`) packages, excludes root catalog metadata (`manifest.json`, `icon.png`, `README.md`, `CHANGELOG.md`, `LICENSE*`), and applies profile `.cfg`/`.ini` overrides.
- **Protected save directories:** deployment and live config sync reject any relative path under `saves`, `savedata`, `save`, `userdata/saves`, `userdata/savedata`, or `userdata/save` (case-insensitive).
- **Journal and backups:** per-installation rollback state lives in Waypoint's private data directory under `deployments/<installation_id>/` containing `journal.json` (phases: `staging` → `backed-up` → `deploying` → `committed`, plus `restored` and `rolled-back`), `deployment-meta.json`, and `vanilla/` backups of every overwritten pre-existing file verified by SHA-256. On error during deployment, `DeploymentEngine` automatically rolls back written files and restores backups.
- **Manager commands:** `get-deployment-status`, `preview-profile-deployment`, `deploy-profile-to-installation` (requires `confirmed: true`), `verify-profile-deployment`, `restore-installation-vanilla` (requires `confirmed: true`), and `recover-installation-deployment` (requires `confirmed: true`).

Optional game-folder deployment is strictly file management outside the game process: it never installs a verified Waypoint loader, never attaches to a game process, and never enables modded launch (`support/compatibility.json` remains `cells: []`).

## Install/update transaction

1. Resolve the selected package version, source, compatibility, dependencies, and expected file list.
2. Download into a temporary staging directory outside the game installation.
3. Verify package identity, expected hash/signature when available, size limits, archive entries, and destination ownership.
4. Reject path traversal, absolute paths, symlink escapes, unexpected file types, protected save paths, and writes outside the selected profile/game root.
5. Write a transaction journal and back up the files Waypoint owns or will replace.
6. Commit the staged files, verify the committed inventory, and mark the operation complete.
7. On failure, restore the previous inventory and preserve an error report. On next start, detect unfinished journals and offer the recovery action.

## Ownership and uninstall

Waypoint removes only files listed in its ownership manifest or deployment journal. If a file changed outside Waypoint after installation or deployment, Waypoint does not overwrite or delete it silently: private-store uninstall skips modified files, and vanilla restore preserves user-modified deployed files while reporting them explicitly.

## Recovery guarantees

- **Private package-store recovery** (`list-package-recovery`, `preview-package-recovery`, `discard-package-recovery`, `restore-package-recovery`) is confined to Waypoint's private package store and never touches game directories or saves. Pending operations surface in **Settings → Diagnostics & Recovery** and via the **auto-surfacing top recovery banner** across all three shells.
  - `list-package-recovery` returns at most 256 bounded manifest summaries without hashing package trees; larger stores fail closed for review. A listed uninstall is only a restore candidate until verified.
  - `preview-package-recovery` hashes and validates the selected operation and returns up to 100 relative file names plus total count/size, a truncation flag, and stable reason codes. Native shells show at most 20 paths per confirmation.
  - `discard-package-recovery {operation_id, confirmed: true}` accepts incomplete staging only; an interrupted uninstall is never offered for discard. `restore-package-recovery {operation_id, confirmed: true}` accepts an interrupted uninstall only after the manifest and complete file tree pass verification. Both serialize with package imports and cleanup.
- **Game-folder deployment recovery** (`recover-installation-deployment`, `restore-installation-vanilla`) inspects `deployments/<installation_id>/journal.json`, rolls back interrupted `staging`, `backed-up`, or `deploying` phases, or cleanly removes unmodified deployed files and restores verified `vanilla/` backups from a `committed` deployment while preserving user-modified files and excluding protected save paths. Interrupted deployments surface via the Mods Deploy `"Recovery Needed"` action across all three shells, the top recovery banner on macOS and Windows, and the Diagnostics & Recovery card on Windows.
- **Failure fallback:** if rollback cannot complete, Waypoint marks `recovery-required`, preserves remaining backups, and records actionable diagnostics.

## Download trust

Catalog metadata is untrusted input. Show source and author, validate declared identity, preserve hashes, and report missing signatures or computed-on-download checksums instead of implying verification. Do not run scripts or installers from archives inside the manager process.

## Related documents

- [Catalog sources and cached metadata](catalogs.md)
- [Game loading and injection boundary](loading-and-injection.md)
- [Game adapter contract](game-adapter-contract.md)
