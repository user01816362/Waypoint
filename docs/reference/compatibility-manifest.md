# Compatibility manifest

**Status:** Implemented (schema version 1 enforced by CI; `cells` remains `[]` with zero runtime-verified games).

The machine-readable release matrix is [`support/compatibility.json`](../../support/compatibility.json). An empty `cells` list means no game or mod runtime is supported; it is not permission to infer compatibility from a manager's own game-detection result. Both `crates/compatibility` (with `#[serde(deny_unknown_fields)]`) and CI ([`.github/scripts/check_docs.py`](../../.github/scripts/check_docs.py) and [`.github/scripts/check_release_ready.py`](../../.github/scripts/check_release_ready.py)) enforce this exact schema.

## Root fields

The root object contains four required fields and rejects unknown fields:

| Field | Requirement |
|---|---|
| `schema_version` | Must be `1`. |
| `release_platforms` | Non-empty deduplicated list of release target keys (`windows-x86_64`, `macos-arm64`, `linux-x86_64`). |
| `build_targets` | Exactly one object per declared release platform with required non-empty strings `release_platform`, `runner`, `rust_target`, and `host_target`, plus an optional `container_image` string that must include an `@sha256:` digest when set. |
| `cells` | Array of compatibility cell objects (currently `[]`). |

CI asserts that the hosted runner's Rust `host_target` matches the declared entry and builds `rust_target`. Compilation and packaging verify the build target only; runtime game verification remains separate (see [supported platforms](supported-platforms.md)).

## Cell fields

Each object in `cells` requires all 16 non-empty string fields below and accepts one optional `capabilities` object. Any unknown field is rejected by `crates/compatibility`.

| Field | Required | Purpose and allowed values |
|---|---|---|
| `release_platform` | Yes | Declared release target key (`windows-x86_64`, `macos-arm64`, or `linux-x86_64`). |
| `game_id` | Yes | Stable internal game identifier. |
| `game_build` | Yes | Exact tested game build or release identifier. |
| `os_version` | Yes | Tested operating-system baseline version. |
| `cpu` | Yes | Exact CPU architecture (for example, `x86_64` or `arm64`). |
| `runtime` | Yes | Verified engine/runtime backend (for example, Unity Mono or IL2CPP). |
| `loader` | Yes | Verified loader or native adapter identifier. |
| `adapter_version` | Yes | Exact Waypoint adapter version for this cell. |
| `graphics_api` | Yes | Graphics API target for the in-game menu integration. |
| `launch_route` | Yes | Verified launcher or process hand-off route. |
| `menu_route` | Yes | Verified in-game menu rendering and input route. |
| `execution_environment` | Yes | One of `native`, `proton`, or `wine`. |
| `process_namespace` | Yes | Process and filesystem namespace in which the game executes (for example, `host`). |
| `status` | Yes | One of `source-reviewed`, `build-verified`, `runtime-verified`, or `unsupported`. |
| `verified_on` | Yes | Verification date string. |
| `evidence_ref` | Yes | URL or safe repository-relative path (no leading `/` and no `..` path segments) pointing to the narrative verification record. |
| `capabilities` | Optional | `AdapterCapabilities` object declaring independent Tier 1 and Tier 2 booleans (all default to `false`): `identity_verified`, `content_deployment`, `loader_orchestration`, and `waypoint_payload_menu`. See [ADR-0002](../decisions/ADR-0002-runtime-loading.md). |

Both `crates/compatibility` and CI reject duplicate cell identities across the 13 identity fields (`release_platform`, `game_id`, `game_build`, `os_version`, `cpu`, `runtime`, `loader`, `adapter_version`, `graphics_api`, `launch_route`, `menu_route`, `execution_environment`, and `process_namespace`).

## Matching behavior

1. Identify the game from read-only metadata and the user-selected path.
2. Collect build, architecture, runtime, loader, execution-environment, namespace, graphics, and platform evidence.
3. Compare all 13 identity fields against the manifest entries.
4. Permit Modded launch only for a unique matching `runtime-verified` entry.
5. If evidence is missing, unverified, or contradictory, report `unsupported` and leave game files unchanged.

Stable release publication runs [`.github/scripts/check_release_ready.py`](../../.github/scripts/check_release_ready.py) to verify that each declared `release_platform` has a `runtime-verified` cell with required evidence. An unsigned nightly may be published without game support only with `--allow-unsupported-games` as a manager preview that keeps modded launch disabled. The manifest is not a means to bypass a failed check; updating support requires new evidence and a reviewed manifest change.
