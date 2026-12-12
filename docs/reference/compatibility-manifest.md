# Compatibility manifest

**Status:** proposed schema. No game entries are supported yet.

The machine-readable release matrix is [`support/compatibility.json`](../../support/compatibility.json). This document defines its intent. An empty `cells` list means no game/mod runtime is supported; it is not permission to infer compatibility from a manager's own game-detection result.

## Required fields

The root object contains `schema_version`, `release_platforms`, `build_targets`, and `cells`. `build_targets` maps each release key to its GitHub runner, optional digest-pinned build container, and Rust target triple. CI asserts the actual runner host and builds the declared target; runtime verification remains separate.

| Field | Purpose |
|---|---|
| `schema_version` | Version the manifest format independently of the app |
| `game_id` | Stable internal game identifier |
| `game_version` / `build_fingerprint` | Exact tested game release or executable evidence |
| `release_platform` | Release target key, such as `windows-x86_64`, `macos-arm64`, or `linux-x86_64` |
| `os` / `os_version` | Platform and tested OS baseline |
| `cpu` | Exact CPU architecture and process bitness |
| `engine` / `runtime` | Engine and backend, such as Unity Mono or IL2CPP, only when verified |
| `execution_environment` / `process_namespace` | Native vs Proton/Wine and the process/filesystem namespace in which the game executes |
| `graphics_api` | Render integration target for the in-game menu |
| `loader_id` / `loader_version` | Exact supported loader or native adapter |
| `payload_id` / `payload_version` | Expected Waypoint payload identity and version |
| `launch_route` | Verified launcher/process hand-off |
| `capabilities` | Supported install, ordering, config, reload, and shutdown behaviors |
| `artifacts` | Source, version, hash/signature, destination, and owned files |
| `status` | One of `source-reviewed`, `build-verified`, `runtime-verified`, or `unsupported` |
| `verified_on` / `evidence_ref` | Date and review/test record |
| `limitations` | Known unsupported behaviors and user-facing explanation |

## Matching behavior

1. Identify the game from read-only metadata and the user-selected path.
2. Collect build, architecture, runtime, loader, and platform evidence.
3. Compare every required field with a manifest entry.
4. Permit Modded launch only for a matching `runtime-verified` entry.
5. If evidence is missing or contradictory, report `unsupported` and leave game files unchanged.

Stable release publication checks that each declared `release_platform` has a `runtime-verified` cell with required evidence. An unsigned nightly may be published without game support only as a manager preview that keeps modded launch disabled. The manifest is not a means to bypass a failed check. Updating support requires new evidence and a reviewed manifest change.
