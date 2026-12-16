# Using Waypoint

Manage game installations, isolated mod **Presets**, catalogs, configuration files, game-folder deployments, updates, and recovery from Waypoint's native desktop interface. For workspace mode details and platform baselines, see [Library, modes, and launch routes](../onboarding-and-modes.md) and [supported platforms](../reference/supported-platforms.md).

## Workspace navigation

Waypoint uses a game-scoped sidebar and header:

- **Library:** discover, inspect, launch, and select your active game installation.
- **Active game workspace (Mods, Presets, Configuration):** manage mods, load order, catalogs, presets, and configuration scoped to the selected installation. Switch presets anytime from the workspace header or **Presets**.
- **Header Downloads popover:** click **Downloads** in the top bar to check active catalog or app-update transfers and cancel in-progress downloads.
- **Global recovery banner:** appears automatically at the top of the window whenever an interrupted game-folder deployment or private package-store operation requires review.
- **Settings:** configure **General** (appearance and package storage cleanup), **Updates**, **Shortcuts**, and **Diagnostics & Recovery**.

## Set up your library

1. Open **Library** and select **Discover installed games** to scan available Steam, Windows Epic Games Launcher, and optional Heroic (Epic/GOG) metadata, or select **Choose Game Folder…** to add a local app, game folder, or parent folder containing multiple games. Discovery never modifies game files.
2. Open **Installation Details** on a game card to inspect its location, source, identity evidence, compatibility status, and read-only **Runtime Inspection** (executable format, CPU architecture, detected engine, execution environment such as native, Proton, Rosetta, or emulation, and detected loader files).
3. Open **Launch Options…** from a game's actions menu to configure per-installation custom arguments (environment assignments, optional wrapper commands before `%command%`, and game flags) and an optional Proton/Wine proxy DLL override. Copy the generated **Steam Launch Options Preview** directly into Steam when needed.
4. Choose **Play** (or **Play via Steam**) for a standard launch, or choose **Manage Mods** to open the game's workspace. If the installation has no presets yet, Waypoint creates `Default` automatically. Direct Library and Preset selection is the primary flow while existing onboarding history stays preserved in storage.

## Manage mods and catalogs

### Installed mods, dependencies, and load order

- **Search, filter, and sort:** filter installed mods by **All**, **Enabled**, or **Disabled**, search by ID, version, source, or catalog, and sort by **Name**, **Enabled First**, **Version**, **Load Order**, **Updates**, or **Conflicts**.
- **Optimistic toggles and cascade previews:** toggle individual mods in the list. When enabling a mod requires disabled dependencies, or disabling a mod affects enabled dependents, Waypoint shows a cascade preview so you can confirm enabling or disabling the full set together.
- **Atomic bulk actions:** select multiple mods and choose **Enable**, **Disable**, or **Remove** (or use **Enable All** / **Disable All**) to apply changes atomically while respecting dependency rules.
- **Load order:** drag and drop mods in **Load Order** view (or use **Move Up** / **Move Down** in the inspector) to adjust stored load order. Waypoint enforces recorded dependency ordering and uses stored load order when deploying to the game folder.
- **Mod Inspector:** select a mod to inspect its provenance, declared dependencies, version pin/ignore policy, **File Conflicts** (SHA-256 comparison showing which mod wins load order, which is overwritten, and whether overlapping files are identical or differ), and collapsed **Technical Details**.
- **Preset Health Doctor:** open **Preset Health** to review missing or disabled dependencies, file conflicts, and available updates, and use **Enable Dependencies** to fix disabled dependency chains in one click.

### Browse catalogs and update mods

1. Open **Mods → Sources** to manage catalog sources. Add one of the 12 curated community catalog presets via **Add Community Catalog**, or choose **Add Catalog…** to add a custom HTTPS index after reviewing its name and URL.
2. Refresh enabled sources to update local caches; cached catalog results remain searchable offline and display cache freshness (**Fresh cache**, **Stale cache**, or **Not cached**).
3. Open **Mods → Browse** to search packages across **Active Game** or **All Games**, filter by source or preset membership, inspect releases and dependency previews, and select **Review Install Plan** before downloading and staging verified packages into your active preset.
4. When newer catalog versions are available, select **Update** on a single mod or **Update All** to review the resolved package set, dependency actions, and SHA-256 plan fingerprint before staging updates. Catalog downloads and updates stay in Waypoint's private store and active preset until you explicitly deploy.

### Import a local mod

Choose **Import Mod…** (or drag and drop a single `.zip`, `.dll`, `.dylib`, or `.so` file onto **Mods**). Review the archive details, file list, SHA-256 digest, suggested package ID, and version before confirming **Add to Preset**. Imported local mods start disabled in Waypoint's private store and do not touch game files until deployed.

## Deploy a preset and restore vanilla

Optional game-folder deployment applies your active preset's enabled mods and saved config overrides to the selected game installation:

1. In **Mods**, open the deployment menu and select **Deploy Preset…**.
2. Review the deployment preview: planned file count, total size, pre-existing files that will be backed up, config overrides, and load-order overlaps. Waypoint automatically normalizes standard mod-archive layouts and never reads or modifies protected player save directories.
3. Confirm **Deploy to Game Folder** (or **Replace Existing Deployment** if another deployment is active). Waypoint backs up overwritten files, writes a rollback journal, and verifies SHA-256 digests.
4. Use **Verify Files** at any time to confirm deployed files and vanilla backups still match their recorded SHA-256 checksums.
5. Choose **Restore Vanilla…** to remove unmodified deployed files and restore verified vanilla backups; files you edited outside Waypoint are preserved and reported.
6. If power loss or a crash interrupts deployment, choose **Recover Interrupted Deployment…** from the deployment menu or the global recovery banner to roll back the journal and restore verified backups.

> [!NOTE]
> Deploying preset files writes verified mod files into the game folder and supports vanilla restore, but it does not enable verified modded launch or an in-game menu. Runtime-verified game integrations remain unavailable until exact support cells are verified in `support/compatibility.json`.

## Share, sync, and manage presets

- **Create and organize:** in **Presets**, create, select, duplicate, rename, search, or delete presets, and filter between **Active Game** and **All Games** (including **Unassigned** presets). Moving a preset between scopes requires confirmation.
- **Offline share codes:** choose **Copy Share Code** to copy a compact `waypoint-profile:v1:` text string to the clipboard, or choose **Import Share Code…** to paste, preview, and import a preset completely offline with no account required.
- **JSON archives and portable ZIP bundles:** choose **Export** for a JSON copy of a preset, or **Export Portable ZIP…** to bundle the preset together with selected locally stored packages into a new ZIP file. On another computer, choose **Import File…**, inspect the destination scope, package list, and configuration, and choose **Keep Both** or **Replace Existing Preset** if an ID already exists.
- **Folder sync:** choose **Sync with Folder…** to synchronize a preset through any user-selected folder. Waypoint tracks revisions and preserves both copies on divergence so you can choose **Use Local**, **Use Shared**, or **Keep Conflict for Later**.
- **Revision history:** choose **History** on any preset to inspect saved revisions and restore an earlier state as a new revision.

## Edit mod configuration

Open **Configuration** for the active game to edit mod config files and preset-scoped overrides:

- **`.cfg` and `.ini` files (Form and Raw Text):** pick a mod or a config file discovered in the active game installation. Edit structured settings in **Form** mode (losslessly preserving comments, section order, and formatting) or switch to **Raw Text** for direct editing.
- **Live game-folder sync and folder access:** enable **Sync to Game Folder** when saving a file inside an allowed mod config directory to write changes straight to the installation alongside your preset override, or choose **Open Config Folder** to view the directory in your OS file manager.
- **Reset, revert, and unsaved guards:** use **Revert** to discard unsaved edits, or **Reset to Default** to remove a preset override and restore package defaults. Three-way unsaved-change guards prompt you to save or discard edits before switching files, switching tabs, or closing Waypoint.
- **JSON fields and `waypoint.config.json` v1:** use **Configuration → Edit fields** for switches, numbers, and text. Nested names use slash-separated paths and arrays use zero-based positions. A literal slash appears as `~1` and a tilde as `~0`. Edit the full JSON document for larger configurations (up to 1 MiB). The form supports 64 editable values and up to eight levels. Clearing a preset override restores the package defaults, or an empty object if the package has none.

Package authors can include a UTF-8 file named `waypoint.config.json` at the root of their archive. Waypoint checks this file against the stored ownership manifest. The file must fit in 64 KiB. This example declares three required settings:

```json
{
  "schema_version": 1,
  "fields": {
    "showLabels": { "default": true },
    "scale": { "default": 1, "minimum": 0.5, "maximum": 2 },
    "layout": { "default": "compact", "choices": ["compact", "wide"] }
  }
}
```

Version 1 supports 1–64 top-level fields with boolean, number, or string defaults. Numeric limits are inclusive and choices are case-sensitive. Additional JSON keys are preserved. Saving a preset validates the full document. A schema does not enable in-game loading or live configuration changes.

## Manage updates, storage, and settings

### App updates and offline staged-update recovery

1. Open **Settings → Updates** and select **Stable** (default) or **Nightly** (prerelease preview opt-in).
2. Enable **Check for updates when Waypoint opens** to unlock **Automatically download updates**, then save settings. Turning off startup checks also disables automatic downloads. Automatic downloads stage and SHA-256-verify packages only; Waypoint never installs or replaces the running application automatically.
3. Choose **Check for Updates** to check GitHub Releases manually, review version and release notes, and confirm **Stage Update…** to download and verify the package. Monitor progress or cancel active downloads from the header **Downloads** popover.
4. Use **Staged Update Recovery → Verify & Recover** to re-verify previously staged updates offline against their local integrity receipts before installing manually.

Waypoint packages are currently unsigned and not notarized. Keep your previous Waypoint copy until the new version opens successfully; presets and settings are stored separately from the application binary.

### Package storage cleanup

Open **Settings → General → Package Storage** and choose **Scan Unused** to find unreferenced package versions in Waypoint's private store (optionally checking **Include versions retained only for preset history**). Review the reclaimable space and choose **Prune Unused Packages…** to delete only unreferenced versions while leaving active presets and game files untouched.

### Appearance and navigation shortcuts

- **Appearance:** choose **System**, **Light**, or **Dark** in **Settings → General**. Text scaling, contrast, and reduced motion follow your operating system's accessibility settings.
- **Navigation shortcuts:** assign numbers (`1`–`9`) to each section in **Settings → Shortcuts**; Waypoint prevents duplicate assignments and dispatches shortcuts through your OS's native modifier keys. The **Diagnostics & Recovery** shortcut (`open-activity` in saved settings) opens **Settings → Diagnostics & Recovery**.

## Recover from an interrupted operation and export diagnostics

1. If an interrupted deployment or private package-store operation is detected, click the action button in the **global recovery banner** or open **Settings → Diagnostics & Recovery**.
2. Refresh **Package store recovery**, select an item to verify its manifest and review affected files, then confirm **Restore package** (for an intact interrupted uninstall) or **Discard staging** (for incomplete staging).
3. Review **Recent activity** for timestamped operation results, or select **Clear Recent Activity** to hide earlier entries from the list without erasing diagnostic history.
4. Select **Preview Support Bundle** to inspect the redacted JSON snapshot (user paths, emails, credentials, and URL query strings are stripped), then select **Save Preview** to save it to a file.
