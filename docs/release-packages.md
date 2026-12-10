# Release packages

Waypoint publishes platform-specific packages from GitHub-hosted runners. Every release must pass the build, package-format, digest, signing, and signature-verification gates. Stable releases also require runtime-verified support for every declared release platform. A signed nightly may preview the manager before game integrations are supported; it must keep modded launch disabled for every unverified game combination. Missing signing credentials fail an explicit release; there is no ad-hoc or unsigned fallback.

## First-release assets

| Platform | Published files | Installation and trust requirements |
|---|---|---|
| Windows x64 | `Waypoint-windows-x86_64.msix` installer and `Waypoint-windows-x86_64.zip` portable folder containing `Waypoint.exe` and required app-local files | Sign the MSIX and every executable/DLL in the ZIP with a trusted production code-signing identity, timestamp, and verify. Verify ZIP entry paths and digests; GitHub attestation covers the ZIP container bytes. The MSIX is the installer format; the ZIP is the portable option. |
| macOS arm64 | `Waypoint-macos-arm64.dmg` and `Waypoint-macos-arm64.zip`, each containing the same app bundle | Sign every executable with Developer ID, enable the hardened runtime, notarize the distributed containers, staple where supported, and verify the signature and notarization ticket. Ad-hoc signing is a hard failure. |
| Linux x86_64 | `Waypoint-linux-x86_64.AppImage` and `Waypoint-linux-x86_64.tar.zst` portable bundle | Create detached GPG signatures for both files and verify them against the configured full release-key fingerprint. Include compiled gettext catalogs in each package. Publish SHA-256 checksums and GitHub build provenance for every release asset. |

The Windows application executable is `Waypoint.exe` inside the signed MSIX and portable ZIP; the MSIX is the installable package, so there is no separate custom `Setup.exe` bootstrapper. The macOS DMG and ZIP are separate user downloads, not a universal installer. Linux `.deb` and `.rpm` packages are withheld until Waypoint declares and tests exact distribution/version baselines; Linux is not one uniform package target.

All release filenames must include a platform identifier so assets can be published separately without collisions. Each package's `PACKAGE-METADATA.json` records the platform, Rust target, source commit, each output file and SHA-256, signature state, verification method, and package version. The release gate checks the required formats, metadata, checksums, and verified-signature record before publication. The publish job adds build provenance to the release assets.

## Signing credentials

- **Windows:** production-trusted code-signing credentials for MSIX and Authenticode verification. A missing or untrusted signing identity blocks release.
- **macOS:** Developer ID Application identity, Apple notarization credentials, hardened-runtime signing, and successful notarization. A failed or unavailable notary service blocks release.
- **Linux:** the release GPG private key is available only to the hosted release job. Verify the detached `.AppImage.asc` and `.tar.zst.asc` signatures against the configured Waypoint key fingerprint.
- **All platforms:** publish SHA-256 checksums and hosted build provenance. These supplement platform signatures; they do not replace them. The Windows portable ZIP container has no Authenticode signature; its PE files are individually signed and the hosted attestation binds the final ZIP bytes.

Configure these GitHub repository secrets and variables before requesting a nightly or stable release. The workflow checks for every required value without printing it, and fails the release preflight if any are missing.

| Platform | GitHub secrets | GitHub variables |
|---|---|---|
| Windows | `WAYPOINT_WINDOWS_SIGNING_PFX_BASE64`, `WAYPOINT_WINDOWS_SIGNING_PFX_PASSWORD` | `WAYPOINT_WINDOWS_PUBLISHER`, `WAYPOINT_WINDOWS_PUBLISHER_THUMBPRINT` |
| macOS | `APPLE_DEVELOPER_ID_P12_BASE64`, `APPLE_DEVELOPER_ID_P12_PASSWORD`, `APPLE_NOTARY_API_KEY_P8_BASE64` | `APPLE_DEVELOPER_IDENTITY`, `APPLE_TEAM_ID`, `APPLE_NOTARY_API_KEY_ID`, `APPLE_NOTARY_API_ISSUER` |
| Linux | `WAYPOINT_GPG_PRIVATE_KEY_BASE64`, `WAYPOINT_GPG_PASSPHRASE` | `WAYPOINT_GPG_FINGERPRINT` |

The variables are public identifiers; private signing material and passwords belong only in GitHub secrets. Export certificates and keys in the formats required by the platform packaging scripts. Never commit a signing credential.

Never store signing keys in the repository, print credentials in CI logs, publish unsigned fallbacks, or label an artifact signed merely because metadata says so. Packaging scripts must execute the platform verification tools and write metadata only after verification succeeds.

## Release channels

- **Build:** compiles and uploads hosted CI artifacts only. It does not create a tag or GitHub Release.
- **Nightly:** requested for each push to `main`, scheduled daily, and manually selectable. It creates a unique `nightly-<run>-<commit>` prerelease tag and GitHub prerelease after every platform package is built, signed, and verified. It may publish with no runtime-verified game cells, but then the app must clearly show that modded launch is unavailable. A rerun verifies the existing tag, channel, asset names, checksum file, and downloaded asset digests before treating it as already published. If credentials or any release gate are missing or fail, the workflow reports failure after the normal build jobs; it does not silently skip the requested release or create an unsigned tag.
- **Stable:** manually selectable with a version matching the Cargo workspace version from `main`, or triggered by a pushed `v<version>` tag. After every package and runtime-support gate passes, the workflow creates a missing tag at the exact built commit and publishes the signed platform assets. Existing tags pointing elsewhere are rejected.

See [release checklist](release-checklist.md), [compatibility manifest](reference/compatibility-manifest.md), and the [hosted build workflow](../.github/workflows/build.yml).
