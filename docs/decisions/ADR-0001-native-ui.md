# ADR-0001: Native desktop UI shells

**Status:** proposed; architecture selected for implementation planning  
**Date:** 2026-12-10

## Context

Waypoint requires actual OS controls, no HTML/WebView, and no C# project code. Research reviewed native-gui, GPUI, egui, Iced, Slint, GTK/libadwaita, and libui. Toolkit-rendered Rust UI libraries can be native desktop applications without using OS widgets; these are not equivalent to the requested platform controls. `native-gui` offers Win32/GTK 4/AppKit backends, but its reviewed release history was too short to select it as the production dependency. The architecture recommendation favors per-OS shells over a shared Rust core when OS controls and current platform APIs are requirements.

## Decision

Use separate native shells over one Rust core:

- Windows: WinUI 3 with a small C++/WinRT shell.
- macOS: SwiftUI, with AppKit integration where desktop behavior requires it.
- Linux: GTK 4, with optional libadwaita for GNOME.

Each shell calls shared Rust use cases through a narrow, versioned C ABI. C++/Swift are limited to OS UI/integration glue. Product logic, adapters, and game payload remain Rust. Use stable APIs and explicit minimum OS/distribution baselines; no HTML, WebView, Tauri, browser, or local UI server.

## Alternatives considered

| Option | Reason not selected |
|---|---|
| `native-gui` | Candidate for actual widgets through one Rust API, but runtime, accessibility, packaging, and maturity require a dedicated all-OS evaluation before production use. |
| GPUI, egui, Iced, default Slint | Render toolkit controls rather than actual OS widgets; egui remains a possible in-game view layer, not launcher UI or injection. |
| libui-rs | Wraps libui-ng with GTK 3 and maturity limitations; it does not meet the selected current platform stack. |

## Consequences

- Maintain three presentation shells and a stable shared C ABI; share user-journey specifications and acceptance tests.
- Platform shell code may use C++/WinRT and Swift; Waypoint-owned product/game logic remains Rust.
- Native controls do not prove speed or superior accessibility; verify actual product builds and measure them.
- Revisit if shells fail release requirements or a mature one-codebase native-widget library passes the same cross-platform gate.

## Evidence

This decision uses the architecture, native-OS UI, framework-index, and community-review reports supplied in the separate research archive. The reports are evidence inputs, not Waypoint runtime tests; they are intentionally not copied into the product repository.
