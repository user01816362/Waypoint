# Library and launch routes

Choose a game or a folder containing several games in Library. Expand a card to inspect its location and compatibility. Manage Mods selects that installation and reuses its active profile. If the game has no profiles, Waypoint creates Default on first use. Use the profile menu to switch or create another set. The switches in Installed Mods change the active set only. Clear Recent Activity hides earlier entries across restarts and keeps diagnostic records available for support. Settings controls app preferences. Existing setup history is preserved.

## Import a local mod

Choose or drop one ZIP, DLL, dylib or SO file in Mods. Check the active profile, file list and version before confirming. If you switch games, change profiles or edit the profile during review, review the file again before importing. Waypoint stores a private copy, initially disabled. Importing a library does not load it into a game. Only use mods from sources you trust.

The review suggests an editable package ID from a single manifest or the filename. A ZIP can supply a version through `version_number` or `version` in `manifest.json`. Conflicting versions, ambiguous manifests and loose libraries leave the version blank. Manifest details are supplied by the package author. The dependency preview lists up to eight entries and does not install dependencies or link a local file to a catalog.

## Play

For a local Mac app, Waypoint shows Starting while opening the bundle and Running while that app is open. A storefront accepting a launch request does not confirm that the game started. Modded play remains unavailable without a verified game integration.
