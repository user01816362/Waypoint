# Supported platforms

Zero game/platform cells are runtime-verified in [`support/compatibility.json`](../../support/compatibility.json) (`cells` is `[]`). The table below defines the desktop application's declared minimum platform and CI build baselines, not game-support claims. Baselines use current stable platform APIs only; the application does not carry older-OS compatibility branches.

| OS | Desktop shell and SDK baseline | Hosted CI runner | Intended CPU targets | Runtime status | Release state |
|---|---|---|---|---|---|
| Windows | Windows 11 26H2 (`10.0.26300.0+`), Windows SDK `10.0.28000.0`, Windows App SDK `2.7.2`, C++/WinRT `3.1.261203.4`; WinUI 3 shell calling Rust core via C ABI v6 | `windows-2025` | `x86_64` first; ARM64 only after end-to-end verification | Rust payload route unverified | Unsupported until the exact game/build flow passes |
| macOS | macOS 27 (`arm64`), Xcode 27, Swift `6.4`, SwiftUI + AppKit with official Liquid Glass control styles; Rust core via C ABI v6 | `xcode-27` | `arm64` first; `x86_64` only after end-to-end verification | Payload route and OS policy compatibility unverified | Unsupported until exact flow passes under normal OS security settings |
| Linux | Ubuntu `26.10` (`x86_64`), GTK `4.24` (`gtk4-rs 0.11.5`), libadwaita `1.10` (`libadwaita-rs 0.9.2`), `gettext-rs 0.9.0`; Rust core via shared in-process command client | `ubuntu-26.04` with digest-pinned `ubuntu:26.10` container | `x86_64` first; ARM64 only after end-to-end verification | Distribution/runtime/loader route unverified | Unsupported until exact game/build/distro flow passes |

Shared Rust workspace baseline: Rust Edition `2024`, minimum supported Rust version (MSRV) `1.85`, and manager C ABI version `6` (`crates/desktop-ffi`).

The Windows shell builds against Windows SDK `10.0.28000.0` and keeps all OS API calls within the declared Windows 11 26H2 (`10.0.26300.0+`) runtime baseline without version checks or older-OS fallbacks. macOS uses SwiftUI's system Liquid Glass for control and navigation styling without custom material emulation or availability branches. Linux compiles with GTK `4.24` (`v4_24`) and libadwaita `1.10` (`gtk_v4_24`, `v1_10`) features enabled and requires the declared Ubuntu `26.10` runtime. Repository baseline constraints in [`.github/scripts/check_docs.py`](../../.github/scripts/check_docs.py) were verified on 2026-12-16; external platform package versions and runner baselines were checked on 2026-12-11 against the [Windows SDK overview](https://learn.microsoft.com/en-us/windows/apps/windows-sdk/), [Windows App SDK stable channel](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/stable-channel), [Apple Liquid Glass materials guidance](https://developer.apple.com/design/human-interface-guidelines/materials), and [GTK stable source index](https://download.gnome.org/sources/gtk/).

## Status definitions

- `source-reviewed`: sources describe a route; no Waypoint build/runtime proof.
- `build-verified`: Waypoint artifact builds for the stated OS/architecture; game behavior is untested.
- `runtime-verified`: the exact game/build/OS/CPU/runtime/loader flow passed the release checks.
- `unsupported`: missing/conflicting evidence, failed checks, or a security policy blocks the route.

Only `runtime-verified` cells can appear as supported in a public release. Third-party compatibility statements and CI compilation do not upgrade Waypoint's status.

## Required evidence per cell

Structured machine-checked fields live in [`support/compatibility.json`](../../support/compatibility.json): each cell must populate all 16 required string fields and may declare the optional `capabilities` struct (see the exact schema in the [compatibility manifest](compatibility-manifest.md)).

The narrative verification record linked at each cell's `evidence_ref` documents the complete test evidence for that run: toolkit/API baseline, installation and deployment result, Standard and Modded launch result, payload acknowledgement and in-game menu result, clean exit, recovery/vanilla-restore result, and any known limitations.
