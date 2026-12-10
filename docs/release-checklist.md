# First-release checklist

**Status:** template. No release checks are complete.

## Product scope

- [ ] Every feature in [FEATURES.md](../FEATURES.md) is implemented and accepted for the named support cells.
- [ ] Exclusions and unsupported cases are visible to users.
- [ ] No feature is silently deferred while the release claims the full scope.

## Runtime and compatibility

- [ ] Native Rust payload path passes the integration gate in [ADR-0002](decisions/ADR-0002-runtime-loading.md).
- [ ] Each support-matrix row has runtime evidence, not only source/CI/build evidence.
- [ ] Vanilla, Modded, Offline, and Recovery flows pass on every claimed cell.
- [ ] No C# or browser UI is included in Waypoint code/artifacts.
- [ ] Frida, anti-cheat/DRM bypass, stealth, and security-policy bypass are absent from the player release.

## Files and recovery

- [ ] Package identity, hashes/signatures, archive paths, destination roots, and ownership manifests are checked.
- [ ] Interrupted install/update recovery and rollback pass.
- [ ] Restore-vanilla does not delete unmanaged or user-changed files.
- [ ] Profile import/export and sync conflict handling preserve both revisions.

## UI and support

- [ ] Native UI, accessibility, keyboard, high contrast, scaling, RTL, and system dialogs pass per OS.
- [ ] Update, onboarding skip/resume, diagnostics preview, and log redaction pass.
- [ ] User guide, supported-platform reference, release notes, and security contact are current.
- [ ] License and third-party notices are selected and reviewed before distribution.
- [ ] Performance measurements and known limitations are published without unsupported claims.

## Hosted build and release

- [ ] Required Rust and native-shell build jobs pass on GitHub-hosted runners for each advertised OS/architecture.
- [ ] No release workflow invokes an application build on a developer machine.
- [ ] Nightly prerelease assets include commit/target/build provenance and are created only after the verified-support gate passes.
- [ ] Stable first release is tag-triggered and blocked until every required support cell and feature acceptance check passes.
- [ ] Dependency/toolchain/API updates use stable releases and reviewed update automation; preview SDKs are not release baselines.
