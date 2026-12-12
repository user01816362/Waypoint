# Supported platforms

**Status:** no game/platform cells are runtime-verified. These are the desktop application's declared minimum platform baselines, not game-support claims. Baselines use current stable platform APIs only; the application does not carry older-OS compatibility branches.

| OS | Desktop shell | Intended CPU targets | Runtime status | Release state |
|---|---|---|---|---|
| Windows | Windows 11 26H2 (build 26300+) with WinUI 3/C++/WinRT, Windows App SDK 2.7.2, and Windows SDK 10.0.28000; Rust core via versioned C ABI | x86_64 first; ARM64 only after end-to-end verification | Rust payload route unverified | Unsupported until the exact game/build flow passes |
| macOS | macOS 27 with Swift 6.4, SwiftUI, and AppKit; official Liquid Glass control styles; Rust core via versioned C ABI | arm64 first; x86_64 only after end-to-end verification | Payload route and OS policy compatibility unverified | Unsupported until exact flow passes under normal OS security settings |
| Linux | Ubuntu 26.10 with GTK 4.24/libadwaita 1.10 and gtk-rs 0.11.5; Rust core through the shared in-process command client | x86_64 first; ARM64 only after end-to-end verification | Distribution/runtime/loader route unverified | Unsupported until exact game/build/distro flow passes |

The Windows shell builds against the latest stable Windows SDK. Its API use must remain within the declared Windows 11 26H2 runtime baseline because the project does not carry OS-version feature checks or older-OS fallbacks. macOS uses SwiftUI's system Liquid Glass for control and navigation styling; it does not emulate the effect with custom materials. Linux compiles with GTK 4.24 and libadwaita 1.10 features enabled and requires the declared Ubuntu 26.10 runtime. Platform package versions and runner baselines were checked on 2026-12-11 against the [Windows SDK overview](https://learn.microsoft.com/en-us/windows/apps/windows-sdk/), [Windows App SDK stable channel](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/release-channels), [Apple Liquid Glass materials guidance](https://developer.apple.com/design/human-interface-guidelines/materials), and [GTK stable source index](https://download.gnome.org/sources/gtk/).

## Status definitions

- `source-reviewed`: sources describe a route; no Waypoint build/runtime proof.
- `build-verified`: Waypoint artifact builds for the stated OS/architecture; game behavior is untested.
- `runtime-verified`: the exact game/build/OS/CPU/runtime/loader flow passed the release checks.
- `unsupported`: missing/conflicting evidence, failed checks, or a security policy blocks the route.

Only `runtime-verified` cells can appear as supported in a public release. Third-party compatibility statements and CI compilation do not upgrade Waypoint's status.

## Required evidence per cell

Record game version/build, OS version, CPU, engine/runtime, graphics API, loader/payload, launch route, menu renderer/input route, toolkit/API baseline, test date, installation/launch result, overlay result, clean exit, recovery result, and known limitations in the [compatibility manifest](compatibility-manifest.md).
