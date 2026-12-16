# Verification plan

**Status:** Proposed

Hosted CI checks are implemented in [`.github/workflows/build.yml`](../../.github/workflows/build.yml) (Rust formatting, clippy, and unit tests; documentation, error-resource, activity-resource, and GNU gettext 1.0 gates; automated native shell navigation smoke tests on GTK, WinUI, and SwiftUI; and unsigned packaging and integrity gates). Interactive OS runtime, accessibility, performance, and per-game support-cell verification below have not yet been executed.

All app builds and release artifacts run on GitHub-hosted Actions runners. The developer Mac is not a build runner. A successful hosted build proves compilation, automated smoke checks, and packaging integrity only; it does not establish game-runtime support.

## Release flow per support cell

For each game build × OS × CPU × runtime × loader cell:

1. Discover/select the game and record evidence.
2. Confirm the exact compatibility entry in the [compatibility manifest](../reference/compatibility-manifest.md) and explain unsupported cases.
3. Create/select a preset (stored `profile`) and inspect catalog metadata.
4. Install a package into staging; verify hash/path checks, ownership manifest, and rollback after forced failure.
5. Enable/update/remove a mod and confirm only owned files change.
6. Launch through the Standard and Modded routes; require a positive payload-ready acknowledgement for Modded.
7. Open/close the in-game menu, exercise keyboard/input/focus, and verify game state remains stable.
8. Exit normally and through a failed launch; inspect logs and restore/recovery state.
9. Test offline behavior, stale metadata, preset import/export, and sync conflict preservation.
10. Repeat the same flow on all OS/CPU cells advertised as supported.

## UI checks per desktop OS

Verify native controls, keyboard navigation, native dialogs, accessibility labels, VoiceOver/Narrator/Orca behavior as applicable, IME composition/candidate input, focus restoration after dialogs, text scaling, high contrast, reduced motion, RTL layout, update prompts, package sizes and hashes, unsigned-package OS warnings, and distribution behavior.

Rust builds enforce warnings-as-errors via `clippy ... -- -D warnings`, and the Windows C++/WinRT project enforces `/W4 /WX` (`Level4` and `TreatWarningAsError`). Treating Swift deprecation diagnostics as errors on macOS is currently a policy rule and is not yet enforced by a compiler flag in `platform/Package.swift`. The launcher and in-game menu have separate checks; a canvas overlay is not assumed to expose native screen-reader semantics.

## Performance evidence

Measure manager cold/warm startup, idle CPU/memory, search/list response, install/update time, and overlay frame-time/allocation overhead on the same game build and hardware. Record baseline, method, sample count, and p50/p95. Do not present third-party benchmarks as Waypoint measurements.

## Evidence record

Each result records date, app commit, game build, OS version, CPU, runtime, loader, graphics API, scenario, expected result, observed result, and logs/artifact references. A CI compile matrix is build evidence only.

## GitHub Actions release flow

[`.github/workflows/build.yml`](../../.github/workflows/build.yml) runs the following job chain:

```text
probe ─► validate ─┬─► release-preflight ────┐
                   └─► resolve-dependencies ─┴─► build (matrix) ─► release-gate ─┬─► publish-nightly
                                                                                 └─► publish-stable
```

| Job | Responsibility |
|---|---|
| `probe` | Checks workspace presence and emits the platform build matrix from `support/compatibility.json`. |
| `validate` | Runs `check_docs.py`, `check_error_resources.py`, `check_activity_resources.py`, and GNU gettext 1.0 catalog coverage checks. |
| `release-preflight` | Resolves `build`, `nightly`, or `stable` mode, validates tags and workspace version parity, and runs `check_release_ready.py` (with `--allow-unsupported-games` for nightlies). |
| `resolve-dependencies` | Validates or generates the shared `Cargo.lock` artifact for the matrix jobs. |
| `build` | Runs per-platform Rust format/clippy/test/release builds, builds and smoke-tests each native shell (`windows-2025` WinUI + `Tests/Navigation.ps1` UI Automation; `xcode-27` SwiftUI + `swift test`; `ubuntu-26.04` in digest-pinned `ubuntu:26.10` container for GTK 4 + `dbus-run-session -- xvfb-run` navigation test), and packages unsigned release assets when publication is requested. |
| `release-gate` | Downloads all platform package directories, runs `check_release_ready.py --artifacts-dir`, and detects GitHub artifact attestation availability (`attestation_available`). |
| `publish-nightly` / `publish-stable` | Re-runs `check_release_ready.py`, assembles release assets and `SHA256SUMS`, attaches GitHub provenance attestations via `actions/attest@v4` when `attestation_available == 'true'`, and publishes the GitHub Release. |

Key release-flow policies:

- All three native shells already build, run automated navigation smoke tests, and package on their respective hosted runners (`windows-2025`, `xcode-27`, and `ubuntu-26.04` with the digest-pinned `ubuntu:26.10` container).
- Each platform package records `PACKAGE-METADATA.json` with `schema_version`, `release_platform`, `rust_target`, `commit_sha`, `package_version`, `signature_status`, `files` (relative paths and SHA-256 digests), and `signature_verification`. Recording the exact toolchain/SDK baseline and compatibility-manifest digest in metadata are optional planned additions.
- An automatic unsigned nightly prerelease is published only after every required platform build, package, and digest gate succeeds. GitHub provenance attestation (`actions/attest@v4`) is attached when repository visibility and plan support it (`attestation_available == 'true'`) and is not a blocking gate for nightly previews. A manager-preview nightly may have no runtime-verified game cells only when its release notes state that modded launch is unavailable.
- A stable release requires every declared platform to have a `runtime-verified` cell in the [compatibility manifest](../reference/compatibility-manifest.md) and the full [release checklist](../release-checklist.md) to pass. Keep nightly artifacts distinct from stable releases (see [release packages](../release-packages.md)).
- [`.github/dependabot.yml`](../../.github/dependabot.yml) currently covers `github-actions` only; `Cargo.toml` and `Cargo.lock` exist in the workspace, and Cargo ecosystem Dependabot updates remain pending. Use stable toolchains/SDKs, keep lockfiles, and refresh platform baselines on a scheduled maintenance review; "latest" means latest stable and supported, never preview.
