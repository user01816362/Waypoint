# Linux packaging

The first-release contract is a detached-GPG-signed `.AppImage` and `.tar.zst` for x86_64, built on the Ubuntu 24.04 GitHub-hosted runner to preserve a conservative glibc baseline. The packaging job compiles the gettext catalogs into the application bundle and verifies both detached signatures and hashes before writing `dist/linux-x86_64/PACKAGE-METADATA.json`. Do not create `.deb` or `.rpm` packages until a named distribution/version baseline is added to the compatibility record and tested. See [release package formats](../../docs/release-packages.md).
