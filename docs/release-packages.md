# Release packages

Waypoint publishes unsigned platform packages from GitHub-hosted runners. Release workflows verify each package's exact file set, SHA-256 digests, source commit, target, and compatibility data. They attach a GitHub build-provenance attestation (`actions/attest@v4`) when repository visibility and plan support it; otherwise the workflow logs why attestation was skipped and continues publication with `SHA256SUMS` and the workflow link. Waypoint does not sign packages with platform certificates or GPG keys. A checksum and provenance attestation help verify the bytes and build source; they do not make an unsigned app trusted by the operating system.

## First-release assets

| Platform | Published files | Installation notes |
|---|---|---|
| Windows x64 | `Waypoint-windows-x86_64.msix` and `Waypoint-windows-x86_64.zip` portable folder containing `Waypoint.exe` and required app-local files | The MSIX is unsigned and intended for testing. Windows may show a warning. Installing an unsigned MSIX with `Add-AppxPackage -AllowUnsigned` requires an elevated PowerShell session for an app containing executable code. The portable ZIP does not require MSIX installation; Windows may still show a security warning when launching the app. |
| macOS arm64 | `Waypoint-macos-arm64.dmg` and `Waypoint-macos-arm64.zip`, each containing `Waypoint.app` | Packages carry no Developer ID signature or Apple notarization (`signature_status: unsigned` and `signature_verification.result: not-signed`). [`packaging/macos/package.sh`](../packaging/macos/package.sh) applies a local ad-hoc Mach-O signature (`codesign --force --sign -`) required for arm64 execution after rpath rewriting. Gatekeeper may still block launch; verify the downloaded checksum before opening it. The macOS 27 package job creates and mounts its DMG with `diskutil image`. Apple documents the available user override in [Open apps safely on your Mac](https://support.apple.com/en-us/102445). |
| Linux x86_64 | `Waypoint-linux-x86_64.AppImage` and `Waypoint-linux-x86_64.tar.zst` portable bundle | No GPG signature is attached. `Waypoint-linux-x86_64.tar.zst` packages the reproducible `AppDir/` tree pinned to the source commit timestamp (including `AppRun`, bundled Ubuntu runtime libraries, icons, `.desktop`, and compiled `.mo` catalogs). Verify the downloaded checksum before running the AppImage or extracted executable. |

Linux `.deb` and `.rpm` packages are not provided until Waypoint declares and tests exact distribution/version baselines. Linux is not one uniform package target.

## Integrity and provenance

Every platform package directory contains `PACKAGE-METADATA.json` with its `schema_version`, `release_platform`, `rust_target`, `commit_sha`, `package_version`, `signature_status: unsigned`, `files` (relative paths and SHA-256 digests), and `signature_verification` disclosure. During release assembly, [`.github/scripts/assemble_release_assets.sh`](../.github/scripts/assemble_release_assets.sh) renames each platform's metadata file to `Waypoint-<platform>-PACKAGE-METADATA.json` in the published release assets and includes it in `SHA256SUMS`.

The release gate runs [`.github/scripts/check_release_ready.py`](../.github/scripts/check_release_ready.py) to verify that every required format exists, matches its digest, carries metadata for the exact built commit, and declares `signature_status == "unsigned"` with `signature_verification.result == "not-signed"`. GitHub build-provenance attestation (`actions/attest@v4`) is attached when repository visibility and plan support it (`attestation_available == 'true'`); when unavailable, the workflow logs the skip reason cleanly and publishes without attestation while retaining `SHA256SUMS` and the workflow link. Checksums alone are not described as provenance.

The workflow does not require signing credentials. It publishes the nightly tag and prerelease automatically after every platform build, package, and digest check succeeds; provenance attestation is attached when available and is not a publication prerequisite. A failed build or integrity check blocks publication; the workflow must not report a successful release when a requested nightly or stable release was skipped. Stable releases additionally require runtime-verified support for every declared release platform.

## Release channels

- **Build:** compiles and uploads hosted CI artifacts only. It does not create a tag or GitHub Release.
- **Nightly:** requested for each push to `main`, scheduled daily, and manually selectable. After all platform packages pass their integrity gates, it creates a unique `nightly-<run_number>-<40-char-sha>` prerelease tag and GitHub prerelease. Nightlies may preview the manager without runtime-verified game cells; the app keeps modded launch disabled and states that game support is unavailable. A rerun verifies the existing tag, release channel, asset names, checksum file, and downloaded asset digests before treating it as already published.
- **Stable:** manually selectable with a version matching the Cargo workspace version from `main`, or triggered by a pushed `v<version>` tag. It requires runtime-verified support for every declared platform, passes the same package integrity gates, then creates a missing tag at the exact built commit and publishes the assets. Existing tags pointing elsewhere are rejected.

See the [release checklist](release-checklist.md), [compatibility manifest](reference/compatibility-manifest.md), and [hosted build workflow](../.github/workflows/build.yml).
