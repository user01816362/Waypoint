# macOS shell

This directory owns the Waypoint desktop shell implemented with SwiftUI and AppKit integration where needed. It contains macOS presentation and OS integration only. It calls shared Rust use cases through the versioned C ABI; product behavior and game payload behavior remain in Rust.

Use the latest stable Xcode/macOS SDK available on the versioned GitHub-hosted macOS runner; Xcode 27.2 was current in the 2026-12-10 research review. Declare the minimum deployment target. Prefer SwiftUI; use current AppKit APIs for desktop-specific gaps. For modern multi-column navigation use [`NavigationSplitView`](https://developer.apple.com/documentation/swiftui/migrating-to-new-navigation-types) rather than deprecated `NavigationView` patterns, and follow current accessibility APIs rather than deprecated identifiers. Treat Swift deprecation diagnostics as errors in Waypoint-owned code.

Record signing/notarization, entitlements, package format, and architecture support before implementation. Keep shell project files here and installable package scripts in [`../../packaging/macos`](../../packaging/macos).

The manager must not weaken Hardened Runtime or SIP, and must not request an entitlement as an injection workaround. Local builds are not used; GitHub Actions is the macOS build environment.
