# First-release checklist

**Status:** template. No release checks are complete.

## Product scope

- [ ] Every feature in [FEATURES.md](../FEATURES.md) is implemented and accepted for the named support cells.
- [ ] Exclusions and unsupported cases are visible to users.
- [ ] No feature is silently deferred while the release claims the full scope.

## Runtime and compatibility

- [ ] Native Rust payload path passes the integration gate in [ADR-0002](decisions/ADR-0002-runtime-loading.md).
- [ ] Each support-matrix row has runtime evidence, not only source/CI/build evidence.
- [ ] Standard and Modded launch routes, Offline use, and Recovery flows pass on every claimed cell.
- [ ] No managed project payload or browser-based desktop UI is included in Waypoint artifacts.
- [ ] General-purpose process instrumentation, anti-cheat/DRM bypass, stealth, and security-policy bypass are absent from the player release.

## Files and recovery

- [ ] Package identity, hashes, archive paths, destination roots, and ownership manifests are checked.
- [ ] Interrupted install/update recovery and rollback pass.
- [ ] Restoring the original game state does not delete unmanaged or user-changed files.
- [ ] Profile import/export and sync conflict handling preserve both revisions.

## UI and support

- [ ] Native UI, accessibility, keyboard, high contrast, scaling, RTL, and system dialogs pass per OS.
- [ ] Update, game selection and profile switching, diagnostics preview, and log redaction pass.
- [ ] User guide, supported-platform reference, release notes, and security contact are current.
- [ ] License and third-party notices are selected and reviewed before distribution.
- [ ] Performance measurements and known limitations are published without unsupported claims.

## Hosted build and release

- [ ] Required Rust and native-shell build jobs pass on GitHub-hosted runners for each advertised OS/architecture.
- [ ] No release workflow invokes an application build on a developer machine.
- [ ] [First-release package formats](release-packages.md) are built per OS, marked unsigned, checksummed, integrity-verified, and accompanied by a GitHub provenance attestation when the repository visibility and plan support it. If attestation is unavailable, the release must say so and retain the checksum and workflow links.
- [ ] Nightly previews are requested on every push to `main`, on the daily schedule, and manually; each gets a unique tag and is published only after all build, package, and digest gates pass. GitHub provenance attestation is attached when available and explicitly reported as unavailable otherwise. Unsupported game integrations remain disabled.
- [ ] Stable release can be manually requested with a version matching the workspace; after all gates pass, a missing tag is created at the exact built commit.
- [ ] Existing release tags, assets, prerelease state, and checksum manifests are checked before a rerun can complete as an idempotent no-op.
- [ ] Dependency/toolchain/API updates use stable releases and reviewed update automation; preview SDKs are not release baselines.
