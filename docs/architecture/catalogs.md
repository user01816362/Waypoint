# Catalog sources and cached metadata

Waypoint includes a manually refreshed [project catalog](../../support/catalog.json). It ships with zero package listings until releases are reviewed. The index becomes reachable after publication to main. Existing custom sources retain their provenance. A matching custom ID or a full source list prevents automatic registration. A player can add a source after reviewing its name and HTTPS index URL and explicitly confirming the action.

## Ownership and persistence

The Rust manager core owns catalog source validation, index validation, package search, and cache freshness. Source configuration and validated cache indexes live in Waypoint's application data under `catalogs/`; the game process never receives catalog URLs or performs catalog downloads.

Source-list writes and cache updates are staged as temporary regular files and atomically renamed into place. Reads reject symlinks, non-regular files, oversized source documents, oversized indexes, invalid schema versions, invalid package metadata, and catalog identity mismatches. The serialized cache budget is bounded to 256 MiB across loaded caches and during new refreshes. Parsed indexes can occupy more resident memory than their serialized size. If an existing cache cannot be loaded or exceeds that aggregate serialized bound, it is left on disk, ignored in memory, and a safe diagnostic event is recorded. Refreshing one catalog replaces only that catalog's cached index; failed refreshes preserve its previous cache.

Disabling a source hides its packages from search while preserving its cache. Removing a custom source requires confirmation and removes only its Waypoint-owned source record and cache file. Included sources cannot be removed through this command.

## Network and freshness

Refresh uses Waypoint's bounded HTTPS client through the catalog fetcher. It validates the returned index and catalog ID before writing cache data. Network access is performed after releasing the manager-state mutex, and a core handle permits only one in-flight refresh per catalog to prevent overlapping responses from overwriting each other. The fetcher is blocking, so native shells must call `refresh-catalog` on a worker thread and return the result to the UI thread. No source URL is copied into diagnostic events.

Each source summary reports its provenance, enabled state, package count when a valid cache is loaded, last successful fetch time, and one freshness value:

- `missing`: no valid index is available in memory;
- `fresh`: the cache is within the 24-hour default TTL;
- `stale`: the cache is older than that TTL;
- `clock-skew`: the saved fetch timestamp is in the future relative to the current clock.

The source summary separately reports the most recent refresh attempt in the current process session as `not-checked`, `running`, `succeeded`, or `failed`, with its timestamp and a stable error code when it failed. This transient status resets when Waypoint restarts; a failed attempt marks otherwise fresh cached results stale across browsing, dependency previews and updates. The last successful fetch time remains unchanged.

Search is local and works from cached indexes while offline. Until a package installation record exists, the UI labels the filter as active-profile membership; it uses package IDs declared in the active profile and does not claim those package files are installed. Results contain only package IDs, names, authors, and descriptions plus source provenance and cache freshness; the response is capped at 200 rows and sets `truncated` when more matches exist. Full releases, artifacts, dependencies, conflicts, and target information are fetched only when a player opens a package detail. This keeps broad search responses small. Package details are also read from the local cache. Search never implies that a package can be installed into a game: installation remains gated by the selected game's verified capabilities.

Package details include a bounded dependency-plan preview for at most 20 of the newest releases, selected by semantic-version precedence rather than catalog array order. The resolver honors dependency version requirements, chooses the highest compatible dependency release, rejects ambiguous package IDs across enabled catalog sources, checks conflicts within the planned closure, detects cycles, and returns dependencies before dependents. When a package ID is ambiguous, the player can disable the unwanted source in Catalog Sources and refresh the preview. The preview identifies each planned package's cache freshness; stale cached metadata remains visible as stale.

The manager copies a compact dependency snapshot while holding its state lock, then resolves that snapshot after releasing the lock. The copy is capped at 100,000 catalog releases. Exceeding the cap keeps package details available and marks the newest 20 releases as blocked with a search-limit reason; any later releases are marked not evaluated. A disabled root catalog also keeps its cached details visible, with the newest previews blocked as unavailable. A preview is only a dependency-closure result: it does not establish game compatibility or permit a modded launch.

`preview-catalog-package-install` resolves the selected release against the exact active profile and revision. Its review lists every package, action, previous version, enabled state, dependency, artifact filename, size, and SHA-256. It returns a fingerprint over that plan and the profile entries the transaction may change. The native shells display this profile-scoped result before asking for confirmation.

`download-catalog-package` requires the preview fingerprint and expected profile revision; the checksum is mandatory in manager ABI version 2. Before network I/O it resolves the selected release again, checks for a matching current-OS/CPU artifact, checks catalog conflicts against the selected profile, and honors version pins and ignored versions. Each artifact is streamed to a bounded private staging file; Waypoint verifies the declared byte count and SHA-256, reviews the ZIP, applies the same path/type/size limits as local imports, and commits the immutable package version to Waypoint's private package store. Redirects are not followed, so the final HTTPS artifact URL must appear in the validated catalog metadata. The full closure is added to the selected profile in one revision-guarded profile save; new entries remain disabled, while existing enabled state and version policies are preserved. A source refresh or profile edit during download invalidates the commit and asks the user to review again. A failed profile save can leave verified immutable packages in private storage for reuse. The operation never writes game files and does not make modded launch available.

Manager requests and responses are both bounded to 16 MiB. Oversized results are returned as a small `response_too_large` error rather than allocating unbounded native-shell response buffers. Exact catalog install reviews are capped at 256 package rows so every accepted plan can be inspected in the platform UI.

`list-profile-mods` includes an `update_candidate` for catalog-backed entries. It reports `available`, `up-to-date`, `ignored`, `pinned`, `blocked`, or `metadata-unavailable`, along with cache freshness and a stable reason code where action is blocked. An actionable candidate also includes the exact candidate version, dependency count, current-platform artifact filename, size, SHA-256, and a SHA-256 fingerprint of the resolved plan and relevant profile entries. The shared core computes one dependency snapshot per profile listing, applies semantic-version precedence (build metadata does not create an update), then preflights each candidate against the selected profile's pins, ignored versions, dependencies, conflicts, and platform artifacts.

The native shells send all selected updates to one `preview-profile-mod-updates` request before confirmation. The core checks the expected profile revision and verifies each list-time fingerprint against the original candidate snapshot, then simulates the updates in order. The result shows every resolved package ID, version, action, enabled state, artifact filename, size, and SHA-256. If an earlier update already supplies a later selected root as a dependency, the result marks it `included-in-update-plan`; the shell shows that row and does not download it twice. Each remaining update receives a fingerprint for its exact sequential profile state.

After confirmation, the shells download updates sequentially and pass each preview fingerprint plus the latest returned profile revision. They do not reload the full profile candidate list before each item. Before network I/O, the core rejects a changed profile or plan fingerprint; after staging it revalidates the catalog plan and profile revision before committing package metadata. A failure stops later updates and reports which earlier profile changes succeeded. These actions update Waypoint's private package store and selected profile only; they do not install files into a game or enable modded launch. This source implementation still requires hosted builds and interactive platform verification.

## Versioned manager command contract

Commands and result envelopes are JSON values carried by the existing versioned manager interface. IDs use the validated domain identifier format. `source_id` and `game_id` may be `null` in search. The `installed_filter` values are `all`, `installed`, and `available`.

| Request | Result |
|---|---|
| `{"type":"list-catalogs"}` | `{"catalogs":[CatalogSummary...]}` |
| `{"type":"add-custom-catalog","id":"...","name":"...","index_url":"https://...","confirmed":true}` | `{"catalog":CatalogSummary}` |
| `{"type":"set-catalog-enabled","id":"...","enabled":true}` | `{"catalog":CatalogSummary}` |
| `{"type":"remove-custom-catalog","id":"...","confirmed":true}` | `{"removed_catalog_id":"..."}` |
| `{"type":"refresh-catalog","id":"..."}` | `{"catalog":CatalogSummary,"package_count":0}` |
| `{"type":"search-catalogs","query":"...","source_id":null,"game_id":null,"installed_filter":"all"}` | `{"results":[SearchResult...],"truncated":false}` |
| `{"type":"get-catalog-package","catalog_id":"...","package_id":"..."}` | `PackageDetail` |
| `{"type":"preview-catalog-package-install","catalog_id":"...","package_id":"...","version":"...","profile_id":"...","expected_revision":1}` | `{"catalog_id":"...","package_id":"...","version":"...","profile_id":"...","revision":1,"plan_sha256":"...","plan_packages":[PlanPackage...],"game_files_modified":false}` |
| `{"type":"preview-profile-mod-updates","profile_id":"...","expected_revision":1,"updates":[{"catalog_id":"...","package_id":"...","current_version":"1.0.0","candidate_version":"1.1.0","expected_plan_sha256":"<candidate fingerprint>"}]}` | `{"profile_id":"...","revision":1,"updates":[Candidate...]}` |
| `{"type":"download-catalog-package","catalog_id":"...","package_id":"...","version":"...","profile_id":"...","expected_revision":1,"expected_plan_sha256":"<required preview fingerprint>","confirmed":true}` | `{"profile_id":"...","revision":2,"package_count":1,"downloaded_count":1,"reused_count":0,"game_files_modified":false,"modded_launch_available":false}` |

`CatalogSummary` contains `id`, `name`, `index_url`, `origin`, `enabled`, nullable `cached_package_count`, nullable `fetched_at_unix_seconds`, `freshness`, `last_refresh_status`, nullable `last_refresh_attempt_at_unix_seconds`, and nullable `last_refresh_error_code`. `SearchResult` contains `catalog_id`, `catalog_name`, `origin`, `freshness`, and a nested package summary with `id`, `name`, `author`, and `description`. `PackageDetail` contains `catalog_id`, `catalog_name`, `origin`, `freshness`, and the full validated catalog `PackageListing`: its ID, name, author, description, optional readme URL, and releases with versions, notes, dependencies, conflicts, target constraints, and download artifacts. Releases also carry a `resolution_preview` object with `status`, `scope`, and either dependency-first package rows (including source freshness) or a stable `error_code` with relevant package IDs.

An actionable update candidate fingerprint binds the resolved package/artifact closure and the existing profile entries that closure may change. `preview-profile-mod-updates` accepts 1–4096 unique update roots, validates the original candidate fingerprints and current profile revision, and returns sequential preview candidates. Each actionable row includes `plan_sha256` and `plan_packages`; each plan package includes its catalog ID, package ID, version, dependency IDs, action (`keep`, `update`, or `add`), previous version, enabled state, and artifact filename/size/SHA-256. A root already brought to its requested version by an earlier selected dependency closure has status `included-in-update-plan` and an empty `plan_packages` list. Every `download-catalog-package` request must include the fingerprint returned for the current plan and profile revision.

Custom-source add and remove reject requests without `confirmed: true`. Add also requires the catalog crate's HTTPS, host, URL-credential, and source-name validation to pass. Adding a source does not trigger a download.

## Transfer activity

Activity shows package and manager downloads. Use Refresh activity on Windows for a new snapshot. Package totals include verified versions reused from disk. Cancellation targets the displayed operation ID. It takes effect between writes or at the final check before commit. A pending network read can delay cancellation until it returns or times out. Repeating a confirmed update starts a new operation.
