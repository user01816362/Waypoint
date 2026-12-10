# Supported platforms

**Status:** no game/platform cells are runtime-verified. These are intended desktop targets, not current support claims.

| OS | Desktop shell | Intended CPU targets | Runtime status | Release state |
|---|---|---|---|---|
| Windows | WinUI 3 + C++/WinRT; Rust core via versioned C ABI | x86_64 first; ARM64 only after end-to-end verification | Rust payload route unverified | Unsupported until the exact game/build flow passes |
| macOS | SwiftUI/AppKit; Rust core via versioned C ABI | arm64 first; x86_64 only after end-to-end verification | Payload route and OS policy compatibility unverified | Unsupported until exact flow passes under normal OS security settings |
| Linux | GTK 4 shell; optional libadwaita on GNOME; Rust core via versioned C ABI | x86_64 first; ARM64 only after end-to-end verification | Distribution/runtime/loader route unverified | Unsupported until exact game/build/distro flow passes |

## Status definitions

- `source-reviewed`: sources describe a route; no Waypoint build/runtime proof.
- `build-verified`: Waypoint artifact builds for the stated OS/architecture; game behavior is untested.
- `runtime-verified`: the exact game/build/OS/CPU/runtime/loader flow passed the release checks.
- `unsupported`: missing/conflicting evidence, failed checks, or a security policy blocks the route.

Only `runtime-verified` cells can appear as supported in a public release. Third-party compatibility statements and CI compilation do not upgrade Waypoint's status.

## Required evidence per cell

Record game version/build, OS version, CPU, engine/runtime, graphics API, loader/payload, launch route, menu renderer/input route, toolkit/API baseline, test date, installation/launch result, overlay result, clean exit, recovery result, and known limitations in the [compatibility manifest](compatibility-manifest.md).
