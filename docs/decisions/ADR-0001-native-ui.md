# ADR-0001: Native desktop UI shells

**Status:** accepted
**Date:** 2026-12-11

## Context

Waypoint requires operating-system controls and a Rust-centered implementation. A single custom-rendered widget toolkit could share more presentation code, but it would not provide the platform controls selected for this product. The research archive did not establish a mature one-codebase option that meets the required control, accessibility, packaging, and current API needs on all three operating systems.

## Decision

Use separate native shells over one Rust core:

- Windows: WinUI 3 with a small C++/WinRT shell.
- macOS: SwiftUI, with AppKit integration where desktop behavior requires it.
- Linux: GTK 4.24 with libadwaita 1.10 on Ubuntu 26.10.

Windows and macOS call shared Rust use cases through a narrow, versioned C ABI because their UI shells are C++/Swift. The Rust GTK shell uses the same versioned command contract through a safe in-process Rust client; it does not cross a C ABI boundary unnecessarily. C++/Swift are limited to OS UI/integration glue. Product logic, adapters, and game payload remain Rust. Use stable APIs and explicit minimum OS/distribution baselines. The desktop shell uses operating-system controls directly.

## Alternatives considered

| Option | Reason not selected |
|---|---|
| Shared custom-rendered toolkit | Could reduce duplicated presentation code, but does not satisfy the requirement for actual operating-system controls. |
| Cross-platform native-widget wrapper | Remains an alternative only if one implementation demonstrates stable APIs, accessibility, packaging, and equivalent behavior on every target OS. |

## Consequences

- Maintain three presentation shells and one shared command contract, with a C ABI for foreign-language shells and a Rust client for GTK; share user-journey specifications and acceptance tests.
- Platform shell code may use C++/WinRT and Swift; Waypoint-owned product/game logic remains Rust.
- Native controls do not prove speed or superior accessibility; verify actual product builds and measure them.
- Revisit if shells fail release requirements or a mature one-codebase native-widget library passes the same cross-platform gate.

## Evidence

This decision uses the architecture and platform UI research supplied in the separate research archive. The reports are evidence inputs, not Waypoint runtime tests; they are intentionally not copied into the product repository.
