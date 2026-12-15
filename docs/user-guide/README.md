# Using Waypoint

## Set up a library

Open Library and scan for installations or choose a folder. Select the installation you want to manage. Store records identify a location. The compatibility details show whether Waypoint can launch that installation with mods.

In Profiles, create a profile for your installation. Switch profiles from Profiles or the workspace header to keep enabled packages and configuration separate. Existing onboarding history is preserved in storage; direct library and profile selection is the primary entry flow.

## Move a profile

Choose Export for a JSON copy of the profile. Choose Export portable ZIP to include selected local packages. Save to a new file. On the destination computer, choose Import and inspect the destination, package list and configuration before confirming. If a profile already exists, choose whether to keep both copies or replace the existing revision.

## Manage updates

Open Settings and select Stable or Nightly. Enable startup checks to make the automatic download switch available. Turn on Auto-update and save settings to download and verify new packages at startup. Turning off startup checks also turns off automatic downloads.

Use Check for Updates to check manually. Confirm a download after reviewing its version and release notes. Activity shows download progress and offers cancellation while a transfer is active.

Waypoint keeps verified downloads in its data folder. Installation is manual. Keep your old application until the new version opens successfully. Profiles are stored separately from the application.

## Recover from an interrupted operation

Open Activity and refresh recovery items. Review the listed files before restoring or discarding a pending operation. Preview diagnostics before exporting a support bundle.

## Edit package settings

Use **Configuration → Edit fields** for switches, numbers and text. Nested names use slash-separated paths and arrays use zero-based positions. A literal slash appears as `~1` and a tilde as `~0`. Edit the full JSON document for larger configurations. The form supports 64 editable values and up to eight levels. Clearing a profile override restores the package defaults, or an empty object if the package has none.

Package authors can include a UTF-8 file named `waypoint.config.json` at the root of their archive. Waypoint checks this file against the stored ownership record. The file must fit in 64 KiB. This example declares three required settings.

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

Version 1 supports 1–64 top-level fields with boolean, number or string defaults. Numeric limits are inclusive and choices are case-sensitive. Additional JSON keys are preserved. Saving a profile validates the full document. A schema does not enable in-game loading or live configuration changes.
