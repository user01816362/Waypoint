# macOS packaging

This directory will own macOS app bundle/DMG packaging, signing and notarization workflow references, and release bundle assembly for the SwiftUI/AppKit shell. `package.sh` must build/package on the GitHub-hosted macOS runner and write installable files plus `PACKAGE-METADATA.json` under `dist/macos-arm64/`. Metadata records the runner target, source commit, signature/notarization state, and each package file's SHA-256. Store credentials in GitHub secrets; never commit signing keys or locally built binaries.
