# Shared Rust crates

Keep shared domain and application behavior here. Add a package when it establishes a stable interface, a real dependency boundary, or a separately built artifact.

| Package | Responsibility |
|---|---|
| `compatibility` | Fail-closed matching against exact runtime evidence |
| `domain` | Validated product, package, and profile types |
| `profiles` | Revisioned profile storage, archive import/export, and restore |
| `catalogs` | HTTPS catalog sources, metadata validation, cache state, and search |
| `network` | Bounded HTTPS requests with redirects disabled |
| `packages` | Safe local archive review and Waypoint-owned package staging |
| `application` | Onboarding, mode gates, launch lifecycle, and operation states |
| `settings` | Validated user preferences and atomic persistence |
| `diagnostics` | Bounded structured logs and previewable redacted bundles |
| `updates` | Stable/nightly release selection and digest-verified staged downloads |
| `desktop-ffi` | Versioned JSON C ABI for native desktop shells |

These crates are shared-core building blocks. Initial GTK, SwiftUI, and WinUI shell source exists, but none of the shells yet covers the full first-release workflow. Package and update code stages data under Waypoint's own data directory; it does not commit changes into game directories or replace the running application. The platform app-update installer and runtime-verified game adapters are not implemented, and modded launch remains unavailable.
