# Waypoint app updates

**Status:** Implemented (stable/nightly checks, SHA-256 staging, and offline staged-update recovery in Rust core and all three native Settings UIs; last-success cache presentation, OS installation, automatic rollback, first-launch verification, and interactive runtime verification remain incomplete).

Stable and nightly release selection, size/digest-verified staging, and receipt-backed offline recovery are implemented in `crates/updates` and exposed through the versioned manager API. Native Settings flows for update checks, explicit or opt-in startup staging, and offline staged-update recovery are connected in all three desktop shells; manual checks always require a separate staging confirmation even when startup staging is enabled. The shared core never replaces the running application.

## Separate update and support checks

Waypoint checks four independent states:

1. **App update:** whether a newer Waypoint version exists on the selected stable/nightly channel.
2. **Game identity:** whether the selected path identifies a known game installation.
3. **Game compatibility:** whether exact game/build/OS/CPU/runtime/loader/execution-environment evidence matches a runtime-verified support cell.
4. **Package integrity:** whether a downloaded app/loader/mod package matches its declared identity and integrity/signature requirements.

An app update never changes a game compatibility result. A game-support update cannot be inferred from a newer app version. Keep these states and error messages separate in UI and diagnostics.

## Channel and update experience

- Stable is the default app channel. Nightly is an explicit opt-in for prerelease testing and is clearly marked.
- Automatic staging is limited to updates found by the opted-in startup check. A manual check always leaves the package unstaged until the user confirms.
- Check for app updates independently of whether a game is detected or modded support is available. Offline checks show the last successful check and do not claim freshness.
- Present version, channel, release notes, source, package size, integrity/signature state, required restart, and rollback behavior before installation.
- Let users defer non-security updates. Preserve profiles and settings, and do not replace files while the manager is running.
- On failure or interruption, retain the last working version or a recovery route and report the exact stage. Never mark an update successful until the new app starts and confirms its version.

## Trust and release source

The release checker uses the official GitHub Releases API and requires a platform-specific asset with a published SHA-256 digest. It streams downloads to a private staging directory and rechecks the digest before returning a staged package. Repeated staging reuses a prior file only after confirming its regular-file type, exact expected size, and digest. A mismatched, unreadable, symlink, directory, or other unexpected entry at the deterministic staging path is moved by directory-entry rename into a private rejected-file directory before a fresh download is attempted; Waypoint does not open or follow that entry. If the operating system refuses the move, staging fails closed and reports the recovery error. Waypoint releases are unsigned, so the UI must label that state plainly and explain the operating-system warning before the user opens or installs a package. A checksum verifies that downloaded bytes match the release metadata; it does not establish publisher identity or replace OS trust checks.

Stable checks use the [latest full GitHub release](https://docs.github.com/en/rest/releases/releases#get-the-latest-release). Nightly checks inspect the most recent 100 releases for a newer nightly sequence. The update checker selects the same installable package filenames published by the release pipeline: `Waypoint-windows-x86_64.zip`, `Waypoint-macos-arm64.zip`, and `Waypoint-linux-x86_64.AppImage`. Stable and nightly releases reuse these names; the selected release tag identifies the package. Nightly builds embed the GitHub run number only when the workflow is publishing a release, so a nightly comparison can distinguish the installed run from the latest published run.

Each published release must have platform-built packages and a `PACKAGE-METADATA.json` artifact record containing release platform, Rust target, source commit, explicit unsigned status, package paths, and SHA-256 for each file. The hosted release gate rejects missing or inaccurate integrity metadata and publishes a build-provenance attestation when supported by the repository visibility and GitHub plan, otherwise retaining `SHA256SUMS` and workflow provenance links. It does not claim that an unsigned package is publisher-signed or trusted by the operating system.

Build packages on the matching GitHub-hosted OS runner. Do not publish raw `target/release` directories as user-installable releases. Keep unsigned-package warnings and platform-specific installation limitations visible in update and release screens.

## Recover a staged package

Each download uses a private temporary path. Waypoint checks the byte count and digest before publishing the package at its final name. It then writes and syncs a separate versioned receipt before renaming it into place. A failed or interrupted download cannot produce a new valid receipt. A crash may leave a temporary file, which recovery ignores. Staging the same release again rechecks the file and recreates any missing receipt.

The Rust API (`crates/updates/src/recovery.rs`) exposes `staged_update_tags` and `recover_staged_update`, wired to the versioned manager commands `list-staged-updates` and `recover-staged-update`:

- `list-staged-updates` (`staged_update_tags`) lists candidate tags for the current platform target without reading package contents.
- `recover-staged-update` (`recover_staged_update`) runs on a worker thread before offering a package for manual installation. It derives the filename from the target and tag, validates the receipt schema, rejects links and non-regular files, and recomputes the package SHA-256 offline. This check detects corruption but cannot authenticate a locally modified receipt.

All three native desktop shells surface retained staged releases in Settings with offline SHA-256 re-verification, verified staged file path display, and visible unsigned-package warnings. Older staged releases remain available by tag. A prior package may never have run successfully, so this history alone cannot prove that a rollback will work. Recovery does not write profiles, settings, installation directories, or game files.

## Acceptance criteria

- Stable updates are the default; nightly use requires user opt-in and remains visibly prerelease.
- App update checking works with no game path and in manager-only/unsupported-game states.
- Unsupported or Proton/Wine-mismatched game cells remain unsupported after an app update.
- Bad checksum, missing release metadata, an unexpected signature-state claim, offline state, interrupted download, failed install, and failed first launch each stop safely with an actionable state.
- Defer, restart, retry, rollback/recovery, and profile preservation pass on every supported OS package.
