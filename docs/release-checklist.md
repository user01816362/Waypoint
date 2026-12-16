# First-release checklist

**Status:** Draft

This checklist is the stable-release ship gate. No stable release checks are complete; hosted CI build, validation, and unsigned nightly preview gates run in [`.github/workflows/build.yml`](../.github/workflows/build.yml).

## Product scope

- [ ] Every feature in [FEATURES.md](../FEATURES.md) is implemented and accepted for the named support cells.
- [ ] Exclusions and unsupported cases are visible to users.
- [ ] No feature is silently deferred while the release claims the full scope.

## Runtime and compatibility

- [ ] Native Rust payload path passes the integration gate in [ADR-0002](decisions/ADR-0002-runtime-loading.md).
- [ ] Each support-matrix row has runtime evidence, not only source/CI/build evidence.
- [ ] Standard and Modded launch routes, Offline use, Recovery flows, and (where Tier 1 `content_deployment` is claimed) transactional game-folder deployment and vanilla restore pass on every claimed cell.
- [ ] No managed project payload or browser-based desktop UI is included in Waypoint artifacts.
- [ ] General-purpose process instrumentation, anti-cheat/DRM bypass, stealth, and security-policy bypass are absent from the player release.

## Files and recovery

- [ ] Package identity, hashes, archive paths, destination roots, and ownership manifests are checked.
- [ ] Interrupted install/update recovery and rollback pass.
- [ ] Restoring the original game state does not delete unmanaged or user-changed files.
- [ ] Preset (profile) import/export and sync conflict handling preserve both revisions.

## UI and support

- [ ] Native UI, accessibility, keyboard, high contrast, scaling, RTL, and system dialogs pass per OS.
- [ ] Update flows, game selection, preset switching, **Settings → Diagnostics & Recovery** (recovery, activity log, redacted support-bundle preview), and CI localization gates ([`check_error_resources.py`](../.github/scripts/check_error_resources.py), [`check_activity_resources.py`](../.github/scripts/check_activity_resources.py), and GNU gettext 1.0 catalog coverage) pass.
- [ ] User guide, supported-platform reference, release notes, and security contact are current.
- [ ] License and third-party notices are selected and reviewed before distribution.
- [ ] Performance measurements and known limitations are published without unsupported claims.

## Hosted build and release

- [ ] In [`.github/workflows/build.yml`](../.github/workflows/build.yml), the `validate` job and all hosted Rust and native-shell build jobs (`windows-2025`, `xcode-27`, and `ubuntu-26.04` with the digest-pinned `ubuntu:26.10` container) pass for each advertised OS/architecture.
- [ ] No release workflow invokes an application build on a developer machine.
- [ ] [First-release package formats](release-packages.md) are built per OS, marked unsigned, checksummed, and integrity-verified. When repository visibility and plan support `actions/attest@v4`, GitHub provenance attestations are attached and verified; when unavailable, the workflow logs the skip reason, retains `SHA256SUMS` and the workflow URL, and the stable release notes explicitly state that attestation was unavailable.
- [ ] Nightly previews run on every push to `main`, on the daily schedule, and via manual dispatch; each gets a unique tag and is published only after all build, package, and digest gates pass. GitHub provenance attestation is attached when available and logged as skipped otherwise while retaining `SHA256SUMS` and the workflow URL. Unsupported game integrations remain disabled.
- [ ] Stable releases trigger via manual `workflow_dispatch` from `main` (with a version matching the Cargo workspace version) or by pushing a matching `v<version>` tag; after all gates pass, a missing tag is created at the exact built commit.
- [ ] Existing release tags, assets, prerelease state, and checksum manifests are checked before a rerun can complete as an idempotent no-op.
- [ ] Dependency, toolchain, and API updates use stable releases and reviewed update automation; preview SDKs are not release baselines. [`.github/dependabot.yml`](../.github/dependabot.yml) currently covers `github-actions` only; Cargo ecosystem update automation remains pending.
