# Profile ownership and installation scope

**Status:** Implemented (shared profile store and all three native desktop shells; user-facing UI labels profiles as "Presets"; interactive platform verification remains pending).

## Ownership model

A profile has one target:

- **Unassigned:** suitable for profile editing, export, and later explicit assignment. It is not implicitly active for a selected installation and cannot be deployed directly to a game folder.
- **Installation:** scoped to one registered installation ID. Until a game identity adapter verifies a canonical identity, separate installations remain separate targets.
- **Game:** reserved for an identity verified by Waypoint's adapter evidence. Store product IDs and display names do not establish this target.

Profile ownership does not declare runtime compatibility. A profile can be correctly scoped to an installation while modded launch remains unavailable for its game, build, operating system, architecture, runtime, loader, or launch route (`support/compatibility.json` remains `cells: []`).

## Persistence and migration

Profile schema version 2 adds an optional serialized target. An omitted target from a schema version 1 profile means Unassigned. The profile store accepts version 1 records and archives, writes version 2 profiles on the next mutation, and exports archive format version 2 while continuing to read version 1 archives.

Active selections are keyed by the profile target. Existing unscoped selection records migrate to Unassigned only; migration never activates one old global profile for every newly discovered installation. Each target keeps its own active profile. IDs for newly created installation-scoped profiles include a stable target-derived suffix so the same visible profile name can be reused for different installations.

Changing a target requires the expected profile revision and explicit confirmation. The store appends a profile revision, clears the old target's active selection when needed, and activates the moved profile in the new target only if that target has no active profile. A failed or stale operation is reported; a scope change never edits game files.

## Manager command contract

- `list-profiles` returns each profile's `id`, `name`, `target`, human-readable `target_display_name`, `revision`, `installed_package_count`, `enabled_package_count`, `is_current`, and `is_active`.
- `create-profile` defaults to the currently selected installation, or Unassigned when no installation is selected.
- `set-profile-target` requires the profile ID, new target, expected revision, and confirmation. Installation targets must exist and be present. Game targets are accepted only when a present registered installation has `identity_status: "game-validated"` with recorded `identity_adapter` provenance.
- **Offline share codes:** `export-profile-code`, `preview-profile-code`, and `commit-profile-code`.
- **Portable ZIP bundles:** `export-profile-bundle`, `preview-profile-bundle`, and `import-profile-bundle`.

When importing a JSON archive, share code, or portable ZIP bundle, Waypoint validates the source target against locally registered installations: if the source installation is absent or a `Game` target lacks a local `GameValidated` installation with `identity_adapter` evidence, preview remaps the import target to the active local scope (or Unassigned) and reports `source_target`, `target`, and `scope_changed` before commit. Explicit `Game` targets on commit are rejected unless a matching locally verified `GameValidated` installation is present.

The onboarding state machine (`crates/application`, `crates/desktop-ffi`) requires the chosen profile target to match its selected installation; onboarding is currently core-API-only while the native shell wizard remains pending. Profile metadata and files remain local to Waypoint; choosing or moving a profile never opts into a runtime route.

## Cross-platform behavior

All desktop shells show each profile's target (labeled as **Presets** in user-facing UI), keep active state distinct for each target, and use the same core scope checks. Assignment or movement is an explicit confirmed action. If an installation disappears, its presets remain available for export and review but cannot become active through a different installation merely because names match.

The same preset can be shared across installations only after both are assigned the same verified Game target through a game identity adapter. Until then, users can copy a preset into a separate installation scope and preserve independent history.

## Offline share codes

`crates/profiles/src/share_code.rs` provides serverless, offline, deterministic share codes with the format `waypoint-profile:v1:<base64url(deflated-zip-profile.json)>`:

- Encodes only the profile metadata archive (`profile.json` inside a single-entry deflated ZIP using URL-safe unpadded base64) — never mod binaries, credentials, or game saves.
- Enforces strict size and archive bounds: at most 128 KiB encoded and 512 KiB decompressed, rejecting symlinks, encrypted entries, extra ZIP entries, or non-canonical trailing base64 bits.
- `preview-profile-code` decodes, validates, checks ID collisions, and previews any scope remapping without mutating the store; `commit-profile-code` applies an explicit conflict resolution (`use-archive-id`, `keep-both`, or `replace-existing`) and validated target.

## Portable profile ZIPs

Use Export portable ZIP in Presets to choose local packages and save to a new file. Ordinary JSON export, offline share codes, and folder sync keep profile metadata only; portable export uses atomic file placement with fallback for filesystems without hard-link support (such as FAT32, exFAT, and SMB). The ZIP includes the profile document, an ownership index, and numbered file contents for up to 128 selected local packages. The archive limit is 1 GiB including metadata. Saves and game folders are excluded.

Import reads the ZIP before confirmation (`preview-profile-bundle`) and displays the package list, byte count, profile contents, collision status, and remapped destination target. `import-profile-bundle` checks the reviewed archive digest again before importing. Existing identical packages can be reused. Conflicting content for an existing version blocks import. A failed profile save can leave verified packages in private storage for reuse. The original ZIP digest in a local package record describes its original source. The portable archive carries extracted files and its own integrity checks. Only import archives from trusted sources.

## Related decisions

- [ADR-0003: profile portability and synchronization](../decisions/ADR-0003-profile-portability.md)
- [ADR-0004: installation-scoped profiles](../decisions/ADR-0004-profile-scope.md)
