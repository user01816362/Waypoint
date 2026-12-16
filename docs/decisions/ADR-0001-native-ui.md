# ADR-0001: Native desktop UI shells

**Status:** Accepted (Implemented in source; interactive platform/accessibility verification pending)  
**Date:** 2026-12-11

## Context

Waypoint requires genuine operating-system controls, accessibility integration, native packaging, and current platform APIs over a Rust-centered manager core. A single custom-rendered widget toolkit could share more presentation code, but it does not deliver native platform controls, system appearance and materials, or platform-idiomatic dialogs and window behavior across Windows, macOS, and Linux. No single cross-platform native-widget wrapper currently meets the required control fidelity, accessibility, packaging, and SDK baseline requirements on all three operating systems.

## Decision

Use separate native shells over one shared Rust core:

- **Windows:** Windows 11 26H2 (build 26300+) with WinUI 3, Windows App SDK 2.7.2, and a small C++/WinRT shell.
- **macOS:** macOS 27 with Swift 6.4, SwiftUI (using system Liquid Glass), and AppKit integration where desktop behavior requires it.
- **Linux:** Ubuntu 26.10 with GTK 4.24 and libadwaita 1.10 (`gtk-rs` 0.11.5).

Windows and macOS call shared Rust use cases through a narrow, versioned C ABI (`crates/desktop-ffi`, `platform/include/waypoint_core.h`) because their UI shells are C++/Swift. The Rust GTK shell uses the same versioned command contract through a safe in-process Rust client (`ManagerClient`) without crossing a C ABI boundary unnecessarily. C++/Swift are limited to OS UI and desktop integration glue; product logic, adapters, and game payloads remain Rust. Use current stable APIs and explicit minimum OS/distribution baselines without older-OS compatibility branches.

## Alternatives considered

| Option | Reason not selected |
|---|---|
| Shared custom-rendered toolkit | Could reduce duplicated presentation code, but does not satisfy the requirement for actual operating-system controls. |
| Cross-platform native-widget wrapper | Remains an alternative only if one implementation demonstrates stable APIs, accessibility, packaging, and equivalent behavior on every target OS. |

## Consequences

- Maintain three presentation shells and one shared command contract, with a C ABI for foreign-language shells and a Rust client for GTK; share user-journey specifications and acceptance checks.
- Platform shell code may use C++/WinRT and Swift; Waypoint-owned product/game logic remains Rust.
- Native controls do not prove speed or superior accessibility on their own; verify actual product builds interactively on each target OS.
- Revisit if shells fail release requirements or a mature one-codebase native-widget library passes the same cross-platform gate.

## References

See [supported platforms](../reference/supported-platforms.md) for the exact SDK baselines, runner targets, and verification status. Official platform documentation and compilation checks are design inputs, not runtime or accessibility verification.
