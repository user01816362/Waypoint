# Release packages

Waypoint publishes unsigned platform packages from GitHub-hosted runners. Release workflows verify each package's exact file set, SHA-256 digests, source commit, target, and compatibility data. They attach a GitHub build-provenance attestation when repository visibility and plan support it; otherwise the release reports that attestation was unavailable and retains the checksums and workflow link. Waypoint does not sign packages with platform certificates or GPG keys. A checksum and provenance attestation help verify the bytes and build source; they do not make an unsigned app trusted by the operating system.

## First-release assets

| Platform | Published files | Installation notes |
|---|---|---|
| Windows x64 | `Waypoint-windows-x86_64.msix` and `Waypoint-windows-x86_64.zip` portable folder containing `Waypoint.exe` and required app-local files | The MSIX is unsigned and intended for testing. Windows may show a warning. Installing an unsigned MSIX with `Add-AppxPackage -AllowUnsigned` requires an elevated PowerShell session for an app containing executable code. The portable ZIP does not require MSIX installation; Windows may still show a security warning when launching the app. |
| macOS arm64 | `Waypoint-macos-arm64.dmg` and `Waypoint-macos-arm64.zip`, each containing the app bundle | The app and containers are unsigned and not notarized. Gatekeeper may block launch. Verify the downloaded checksum before opening it. The macOS 27 package job creates and mounts its DMG with the current `diskutil image` interface. Apple documents the available user override in [Open apps safely on your Mac](https://support.apple.com/en-us/102445). |
| Linux x86_64 | `Waypoint-linux-x86_64.AppImage` and `Waypoint-linux-x86_64.tar.zst` portable bundle | No GPG signature is attached. Verify the downloaded checksum before running the AppImage or extracted executable. |

Windows `.deb` and `.rpm` packages are not provided until Waypoint declares and tests exact distribution/version baselines. Linux is not one uniform package target.

## Integrity and provenance

Every package directory contains `PACKAGE-METADATA.json` with its platform, Rust target, source commit, package version, output file paths and SHA-256 digests, and explicit `signature_status: unsigned` metadata. The release includes `SHA256SUMS` and a GitHub build-provenance attestation when GitHub makes attestations available for the repository. The release gate checks that every required format exists, matches its digest, and has metadata for the exact built commit. If attestations are unavailable, the release remains explicitly unattested and links the workflow run; checksums alone are not described as provenance.

The workflow does not require signing credentials. It publishes the nightly tag and prerelease automatically after every platform build, package, and digest check succeeds; provenance attestation is attached when available and is not a publication prerequisite. A failed build or integrity check blocks publication; the workflow must not report a successful release when a requested nightly or stable release was skipped. Stable releases additionally require runtime-verified support for every declared release platform.

## Release channels

- **Build:** compiles and uploads hosted CI artifacts only. It does not create a tag or GitHub Release.
- **Nightly:** requested for each push to `main`, scheduled daily, and manually selectable. After all platform packages pass their integrity gates, it creates a unique `nightly-<run>-<commit>` prerelease tag and GitHub prerelease. Nightlies may preview the manager without runtime-verified game cells; the app must keep modded launch disabled and state that game support is unavailable. A rerun verifies the existing tag, release channel, asset names, checksum file, and downloaded asset digests before treating it as already published.
- **Stable:** manually selectable with a version matching the Cargo workspace version from `main`, or triggered by a pushed `v<version>` tag. It requires runtime-verified support for every declared platform, passes the same package integrity gates, then creates a missing tag at the exact built commit and publishes the assets. Existing tags pointing elsewhere are rejected.

See the [release checklist](release-checklist.md), [compatibility manifest](reference/compatibility-manifest.md), and [hosted build workflow](../.github/workflows/build.yml).
