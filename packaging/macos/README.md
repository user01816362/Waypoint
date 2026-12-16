# macOS packaging

The GitHub-hosted `xcode-27` runner runs [`packaging/macos/package.sh`](package.sh) to package the existing arm64 SwiftUI build as `Waypoint-macos-arm64.dmg` and `Waypoint-macos-arm64.zip`.

## Signing and Gatekeeper behavior

These packages carry **no Developer ID signature and no Apple notarization**. Package metadata records `signature_status: unsigned` and `signature_verification.result: not-signed`; no signing credentials or notarization steps are used. Because Apple Silicon requires a valid Mach-O code signature to execute binaries after `install_name_tool` rpath rewriting, `packaging/macos/package.sh` applies a local ad-hoc signature (`codesign --force --sign -`) to `Contents/Frameworks/libwaypoint_desktop_ffi.dylib` and `Waypoint.app` and verifies the bundle with `codesign --verify --strict`.

SHA-256 digests and GitHub build provenance (attached when repository visibility and plan support it) help verify downloaded bytes and build origin; they do not identify the publisher or make the app trusted by Gatekeeper. Gatekeeper may warn that the developer cannot be verified or that Apple cannot check the app for malicious software. Apple documents a per-app **Open Anyway** override in System Settings → Privacy & Security after the first attempted launch, when the Mac's management policy permits it. Users should override the warning only after verifying release checksums. Waypoint does not disable Gatekeeper or remove quarantine metadata. See [Apple's guidance for safely opening Mac apps](https://support.apple.com/en-us/102445).

## Inputs

Run [`packaging/macos/package.sh`](package.sh) only on the matching GitHub-hosted `xcode-27` runner after the Rust (`aarch64-apple-darwin`) and SwiftUI release builds have completed.

| Variable | Required value |
|---|---|
| `WAYPOINT_RELEASE_PLATFORM` | `macos-arm64` |
| `WAYPOINT_BUILD_TARGET` | `aarch64-apple-darwin` |
| `WAYPOINT_COMMIT_SHA` | Full 40-character commit SHA |
| `WAYPOINT_OUTPUT_DIR` | Empty output directory (script fails if non-empty to prevent stale artifacts) |

## Bundle staging, verification, and outputs

`packaging/macos/package.sh` performs the following steps:

1. Stages `Waypoint.app` with bundle ID `com.waypoint.manager`, `LSMinimumSystemVersion` `27.0`, the `Cargo.toml` workspace version, [`assets/icons/macos/Waypoint.icns`](../../assets/icons/macos/Waypoint.icns), all SwiftPM `.bundle` resource directories, and (when dynamically linked) `libwaypoint_desktop_ffi.dylib` with rewritten `@rpath` references.
2. Validates `Info.plist` with `plutil -lint`, verifies `arm64` architecture with `lipo -verify_arch arm64`, applies local ad-hoc Mach-O signing (`codesign --force --sign -`), and runs `codesign --verify --strict`.
3. Builds `Waypoint-macos-arm64.zip` via `ditto -c -k --keepParent` and builds `Waypoint-macos-arm64.dmg` (UDZO volume containing `Waypoint.app` and an `/Applications` symlink) via `diskutil image create from`.
4. Verifies the DMG by attaching it read-only (`diskutil image attach --readOnly --nobrowse`), checking `Waypoint.app`, its executable bit, and `Info.plist`, then ejecting; verifies the ZIP by extracting it into a temporary directory and checking the same bundle structure.
5. Atomically writes `PACKAGE-METADATA.json` (temp file + rename) with SHA-256 digests and explicit unsigned metadata.

Final files:

- `Waypoint-macos-arm64.dmg` (unsigned disk image)
- `Waypoint-macos-arm64.zip` (unsigned portable archive)
- `PACKAGE-METADATA.json`

See also [release packages](../../docs/release-packages.md).
