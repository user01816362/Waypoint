# Shared Rust crates

Keep shared domain and application behavior here. Add a package when it establishes a stable interface, a real dependency boundary, or a separately built artifact.

| Package | Responsibility |
|---|---|
| `compatibility` | Fail-closed matching against exact runtime evidence, two-tier `AdapterCapabilities` / `CapabilityTiers`, and `ExecutionEnvironment` definitions |
| `discovery` | Read-only launcher observations (`providers`: Steam, Windows Epic Games Launcher, optional Heroic Epic/GOG), local game/collection scanning (`folders`), read-only binary/engine/arch/environment/loader inspection (`inspect`), validated launch options and Steam launch previews (`launch`), and Waypoint's locked installation registry |
| `domain` | Validated product, package, and profile types, bulk mod actions and dependency cascade previews (`mods`), and symlink-safe, OneDrive/FAT32/exFAT/SMB-compatible atomic I/O (`fs_atomic`) |
| `profiles` | Revisioned profile storage, JSON archive import/export, offline `waypoint-profile:v1:` share codes (`share_code`), revision restore, and lock-guarded folder sync with conflict resolution |
| `catalogs` | HTTPS catalog sources, metadata validation, cache freshness, offline search, streaming community catalog adapter with 12 curated presets (`thunderstore`), and bounded SemVer dependency solver (`resolution`) |
| `network` | Bounded HTTPS client with `PublicDnsResolver` post-DNS SSRF protection, port-443 enforcement, streaming bounded readers, and host-family-scoped redirect allowlists (redirects disabled by default) |
| `packages` | Safe local `.zip`/`.dll`/`.dylib`/`.so` review, immutable private-store staging, portable ZIP bundles (`bundle`), package-store recovery (`recovery`), automatic mod-archive layout normalization (`layout`), SHA-256 file-conflict detection (`conflicts`), transactional game-folder deployment, verification, vanilla restore, and crash recovery with protected save prefixes (`deploy`), and lossless `.cfg`/`.ini` parsing, editing, and allowlisted live game-folder sync (`config_files`) |
| `application` | Onboarding state machine, capability availability and launch-route mode gates, launch lifecycle coordinator, operation records, and `RuntimeHandshake` / in-game menu contracts |
| `settings` | Validated user preferences (schema v2 with v1 migration), navigation shortcut conflict checks, and atomic persistence |
| `diagnostics` | Locked, size-bounded structured JSONL logs with malformed-line recovery and previewable privacy-redacted support bundles |
| `updates` | GitHub Releases stable/nightly release selection (including 40-character nightly tags), SHA-256 verified update staging with corrupted-file quarantine, and offline receipt-verified staged-update recovery (`recovery`) |
| `desktop-ffi` | Versioned JSON C ABI (`ABI_VERSION = 6`) and in-process `ManagerClient` for native desktop shells, coordinating library/catalog/profile/deployment/update/config commands, unused package storage pruning (`storage_cleanup`), and CI-verified registries of 91 activity codes and 29 manager error codes |

These crates implement Waypoint's shared core; see [README.md](../README.md) for the canonical development status summary. Package review, catalog downloads, and local imports stage files inside Waypoint's private data directory without modifying game folders. Optional user-confirmed transactional deployment and allowlisted live config sync write to a canonicalized, non-symlink game installation directory only after explicit confirmation, backed by SHA-256 vanilla backups, protected player save directories, rollback journals, and vanilla restore. App-update code verifies and stages packages offline without replacing the running application. Runtime-verified game adapters (`support/compatibility.json` `cells: []`), modded launch, loader orchestration, and the in-game menu remain unavailable, and native shells still require hosted builds and interactive per-OS verification.
