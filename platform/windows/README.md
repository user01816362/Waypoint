# Windows shell

This directory owns the Waypoint desktop shell implemented with WinUI 3 and C++/WinRT. It contains Windows presentation and OS integration only. It calls shared Rust use cases through the versioned C ABI; profiles, catalogs, package operations, compatibility policy, and game payload behavior remain in Rust.

Use the current stable Windows App SDK only; the latest stable confirmed in the 2026-12-10 research review is 2.7.0 ([stable channel](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/stable-channel), [downloads](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads)). Preview/experimental channels and legacy UWP/WinUI 2 APIs are not production dependencies. Recheck official release notes before each SDK update. Compile the shell on a GitHub-hosted Windows runner with deprecation warnings treated as errors for Waypoint-owned code.

Record the minimum supported Windows version, SDK/toolset versions, signing method, and package format before implementation. Keep shell project files here and installable package scripts in [`../../packaging/windows`](../../packaging/windows).

No C# project code, WebView, or browser UI belongs in this shell. Local builds are not used; GitHub Actions is the Windows build environment.
