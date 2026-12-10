# Windows shell

This directory owns the Waypoint desktop shell implemented with WinUI 3 and C++/WinRT. It contains Windows presentation and OS integration only. It calls shared Rust use cases through the versioned C ABI; profiles, catalogs, package operations, compatibility policy, and game payload behavior remain in Rust.

Use the current stable Windows App SDK and Windows SDK available on the GitHub-hosted Windows runner. Record the minimum supported Windows version, SDK/toolset versions, signing method, and packaging format when implementation starts. Keep shell project files here and distributable package recipes in [`../../packaging/windows`](../../packaging/windows).

No C# project code, WebView, or browser UI belongs in this shell. Local builds are not used; GitHub Actions is the Windows build environment.
