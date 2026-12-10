# macOS packaging

The first-release contract is a `.dmg` and `.zip` containing the arm64 app bundle, built on the `xcode-27` GitHub-hosted runner. Sign all executables with Developer ID and the hardened runtime, notarize the distributed containers, staple where supported, and verify the result before writing `dist/macos-arm64/PACKAGE-METADATA.json`. Missing certificates or notarization credentials fail release packaging. See [release package formats](../../docs/release-packages.md).
