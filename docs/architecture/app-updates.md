# Waypoint app updates

**Status:** stable/nightly release selection and size/digest-verified download staging are implemented in `crates/updates`. UI integration, install handoff, rollback, and automatic application are not implemented. No update is installed by the shared core.

## Separate update and support checks

Waypoint checks four independent states:

1. **App update:** whether a newer Waypoint version exists on the selected stable/nightly channel.
2. **Game identity:** whether the selected path identifies a known game installation.
3. **Game compatibility:** whether exact game/build/OS/CPU/runtime/loader/execution-environment evidence matches a runtime-verified support cell.
4. **Package integrity:** whether a downloaded app/loader/mod package matches its declared identity and integrity/signature requirements.

An app update never changes a game compatibility result. A game-support update cannot be inferred from a newer app version. Keep these states and error messages separate in UI and diagnostics.

## Channel and update experience

- Stable is the default app channel. Nightly is an explicit opt-in for prerelease testing and is clearly marked.
- Check for app updates independently of whether a game is detected or modded support is available. Offline checks show the last successful check and do not claim freshness.
- Present version, channel, release notes, source, package size, integrity/signature state, required restart, and rollback behavior before installation.
- Let users defer non-security updates. Preserve profiles and settings, and do not replace files while the manager is running.
- On failure or interruption, retain the last working version or a recovery route and report the exact stage. Never mark an update successful until the new app starts and confirms its version.

## Trust and release source

The release checker uses the official GitHub Releases API and requires a platform-specific asset with a published SHA-256 digest. It streams downloads to a private staging directory and rechecks the digest before returning a staged package. Waypoint releases are unsigned, so the UI must label that state plainly and explain the operating-system warning before the user opens or installs a package. A checksum verifies that downloaded bytes match the release metadata; it does not establish publisher identity or replace OS trust checks.

Each published release must have platform-built packages and a `PACKAGE-METADATA.json` artifact record containing release platform, Rust target, source commit, explicit unsigned status, package paths, and SHA-256 for each file. The hosted release gate rejects missing or inaccurate integrity metadata and publishes a build-provenance attestation. It does not claim that an unsigned package is publisher-signed or trusted by the operating system.

Build packages on the matching GitHub-hosted OS runner. Do not publish raw `target/release` directories as user-installable releases. Keep unsigned-package warnings and platform-specific installation limitations visible in update and release screens.

## Acceptance criteria

- Stable updates are the default; nightly use requires user opt-in and remains visibly prerelease.
- App update checking works with no game path and in manager-only/unsupported-game states.
- Unsupported or Proton/Wine-mismatched game cells remain unsupported after an app update.
- Bad checksum, missing release metadata, an unexpected signature-state claim, offline state, interrupted download, failed install, and failed first launch each stop safely with an actionable state.
- Defer, restart, retry, rollback/recovery, and profile preservation pass on every supported OS package.
