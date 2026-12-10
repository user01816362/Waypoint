# macOS shell

This directory owns the Waypoint desktop shell implemented with SwiftUI and AppKit integration where needed. It contains macOS presentation and OS integration only. It calls shared Rust use cases through the versioned C ABI; product behavior and game payload behavior remain in Rust.

Use the current stable Xcode/macOS SDK on a GitHub-hosted macOS runner and declare the minimum deployment target. Record signing/notarization, entitlements, package format, and architecture support when implementation starts. Keep shell project files here and distributable package recipes in [`../../packaging/macos`](../../packaging/macos).

The manager must not weaken Hardened Runtime or SIP, and must not request an entitlement as an injection workaround. Local builds are not used; GitHub Actions is the macOS build environment.
