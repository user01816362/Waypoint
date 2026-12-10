# macOS packaging

The GitHub-hosted `xcode-27` runner packages the existing arm64 SwiftUI build as `Waypoint-macos-arm64.dmg` and `Waypoint-macos-arm64.zip`. The script builds the `.app` bundle, includes SwiftPM resource bundles and the Rust core dynamic library when required, checks its plist and architecture, verifies the DMG container, checks both archives, and records SHA-256 digests.

These preview packages are **unsigned and not notarized**. The package metadata records `signature_status: unsigned`; no signing credentials, ad-hoc signatures, or notarization steps are used. SHA-256 digests and GitHub build provenance help verify the downloaded bytes and build origin; they do not identify the publisher or make the app trusted by Gatekeeper.

Gatekeeper may warn that the developer cannot be verified or that Apple cannot check the app for malicious software. Apple documents a per-app **Open Anyway** override in System Settings → Privacy & Security after the first attempted launch, when the Mac's management policy permits it. Users should only override the warning if they trust the source and have verified the release checksums. Waypoint does not disable Gatekeeper or remove quarantine metadata. See [Apple's current guidance for safely opening Mac apps](https://support.apple.com/en-us/102445).

Run `packaging/macos/package.sh` only on the matching GitHub-hosted macOS runner after Swift and Rust release builds have completed. Required inputs are `WAYPOINT_RELEASE_PLATFORM=macos-arm64`, `WAYPOINT_BUILD_TARGET=aarch64-apple-darwin`, `WAYPOINT_OUTPUT_DIR`, and a full `WAYPOINT_COMMIT_SHA`.
