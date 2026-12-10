# Waypoint app updates

**Status:** stable/nightly release selection and size/digest-verified download staging are implemented in `crates/updates`. UI integration, platform signature verification, installer handoff, rollback, and automatic application are not implemented. No update is installed by the shared core.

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

The release checker uses the official GitHub Releases API and requires a platform-specific asset with a published SHA-256 digest. It streams downloads to a private staging directory and rechecks the digest before returning a staged package. This verifies byte integrity against API metadata; the OS shell must still verify the package signature before any installation. A missing signature, asset, or integrity record blocks installation.

Each published release must have platform-built installable packages and a `PACKAGE-METADATA.json` artifact record containing release platform, Rust target, source commit, signed status, package paths, and SHA-256 for each file. The hosted release gate rejects unsigned packages. Signing credentials are required in GitHub Actions; no ad-hoc or unsigned fallback is allowed for release publication.

Keep signing credentials in GitHub Actions secrets with least privilege. Build packages on the matching GitHub-hosted OS runner. Do not publish raw `target/release` directories as user-installable releases. The exact signature format, key rotation, and platform installer format must be set in the corresponding platform packaging decision before shipping automatic updates.

## Acceptance criteria

- Stable updates are the default; nightly use requires user opt-in and remains visibly prerelease.
- App update checking works with no game path and in manager-only/unsupported-game states.
- Unsupported or Proton/Wine-mismatched game cells remain unsupported after an app update.
- Bad checksum/signature, missing release metadata, offline state, interrupted download, failed install, and failed first launch each stop safely with an actionable state.
- Defer, restart, retry, rollback/recovery, and profile preservation pass on every supported OS package.
