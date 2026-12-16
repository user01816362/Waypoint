# Glossary

This reference defines Waypoint's user-facing and technical terms. See [CONTEXT.md](../../CONTEXT.md) for product-level domain concepts and naming guidance.

| Term | Meaning |
|---|---|
| Activity / Diagnostics | Structured operation timeline (with CI-verified localized event codes), pending recovery review, and previewable redacted support-bundle export located under **Settings → Diagnostics & Recovery**. |
| Adapter | Versioned game/platform integration that declares and enforces supported capabilities for one or more compatibility cells. |
| Capability tiers | Independent fail-closed booleans in `CompatibilityCell.capabilities` separating Tier 1 (`identity_verified`, `content_deployment`, `loader_orchestration`) from Tier 2 (`waypoint_payload_menu`). |
| Compatibility cell | One exact game build × OS × CPU × runtime × loader × execution environment × launch/menu route record in `support/compatibility.json`. |
| Deployment | Optional user-confirmed transactional staging and installation of active preset files into a game folder, with automatic mod-archive layout normalization, backup of replaced files, protected save directories, verification, and crash-recoverable journaling. |
| Game payload | Waypoint's separately built Rust code loaded into a selected game through a verified Tier 2 adapter. |
| Loader | Game-compatible bootstrap or framework responsible for loading mods or payloads. |
| Modded launch | Launch through a verified adapter using the selected preset and positive payload-ready acknowledgement. |
| Portable preset bundle | Versioned `.zip` export containing a preset definition together with selected local package archives for offline sharing across machines. |
| Preset | User-facing UI label for an isolated set of mod versions, enabled states, configuration overrides, and load order (stored internally as a `profile`). |
| Preset health doctor | Automated diagnostic check (internal `analyze-profile-health` / profile health doctor) that detects missing dependencies, version/pin issues, disabled requirements, and overlapping file conflicts, and offers one-click fixes. |
| Private package store | Waypoint-owned local storage where downloaded and imported packages are digest-verified and retained independently of game folders. |
| Profile | Internal specification, storage, and protocol term for a **Preset**; scoped to a registered game installation, a verified game ID, or `Unassigned`, with revision history and restore support. |
| Recovery state | Durable journal and staging state used to inspect, roll back, or discard interrupted operations in both the private package store and game-folder deployments. |
| Runtime-verified | Status indicating that the exact stated game/build/OS/CPU/runtime/loader flow ran end-to-end and recorded reproducible evidence. |
| Share code | Compact offline `waypoint-profile:v1:` text token that encodes a preset's package references, enabled state, and metadata for previewed clipboard sharing. |
| Standard launch | Launch through the game's normal route with Waypoint's payload disabled or restored. |
| Storage cleanup | On-demand scan and user-confirmed pruning of stored package versions in the private package store that are no longer referenced by any preset (with an opt-in option for history-retained versions). |
| Vanilla restore | User-confirmed transactional removal of Waypoint-deployed files and restoration of backed-up original game files without deleting unmanaged user files or protected save directories. |
