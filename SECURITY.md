# Security policy

**Status:** Implemented and planned security boundaries. Waypoint is in active development and has not undergone a formal security audit or full per-OS runtime verification.

## Scope and trust boundaries

Waypoint handles game files, third-party mod packages, local presets (stored internally as profiles), and a future separate in-game payload. Treat these as distinct trust zones:

1. Catalog and package metadata are untrusted input.
2. Mod archives and their contents are untrusted third-party files.
3. The manager performs file operations only inside Waypoint's private data directory or explicitly user-confirmed, canonicalized, non-symlink game installation directories (never following symbolic links or reparse points and never modifying protected player save directories).
4. Any future game payload executes inside the target game and can affect that process.

## Implemented safeguards

- **Network and SSRF protection (`crates/network`, `crates/catalogs`, `crates/updates`):** `PublicDnsResolver` validates resolved IP addresses after DNS resolution (rejecting loopback, RFC 1918 private, link-local, CGNAT, unique-local IPv6, NAT64/IPv4-mapped non-public ranges, and `.localhost`/`.local`/`.internal` hostnames). Requests enforce HTTPS on port 443 with no embedded credentials or fragments, bound response sizes, disable redirects by default, and cap redirects to at most three hops within approved host-family allowlists.
- **Symlink-safe atomic filesystem I/O (`crates/domain/src/fs_atomic.rs`):** regular-file reads use `O_NOFOLLOW` on Unix and `FILE_FLAG_OPEN_REPARSE_POINT` on Windows with post-open identity validation and strict size bounds. Atomic writes sync temporary files before replacement and fall back cleanly on filesystems without hard links (such as OneDrive, FAT32, exFAT, and SMB).
- **Archive, deployment, and config boundaries (`crates/packages`):** ZIP preflight validates legacy and ZIP64 central-directory offsets, entry counts, per-file and total uncompressed byte caps, and Windows reserved filenames while rejecting traversal, encrypted entries, symbolic links, and special files. Optional user-confirmed game-folder deployment blocks reads and writes under protected player save prefixes (`saves`, `savedata`, `save`, `userdata/saves`, `userdata/savedata`, `userdata/save`), writes SHA-256-verified vanilla backups and phase journals (`deployments/<installation_id>/journal.json`) before replacing pre-existing files, and preserves user-modified files on vanilla restore. Live installation config sync is restricted to allowlisted config directories.
- **Explicit review and anti-TOCTOU confirmations (`crates/desktop-ffi`):** catalog install and update workflows bind downloads to SHA-256 plan fingerprints and exact preset revisions. Local package import accepts `.zip`, `.dll`, `.dylib`, and `.so` files using single-use 15-minute review tokens (maximum 16 active tokens), stores imported files as disabled private copies without auto-loading them into any game, and requires explicit confirmation for destructive or mutating operations.
- **Launch-option validation (`crates/discovery`):** custom launch arguments and Proton/Wine DLL override inputs reject control characters, shell metacharacters (`;`, `|`, `&`, `<`, `>`, `` ` ``, `$`, `(`, `)`), unterminated quotes, multiple `%command%` placeholders, and unsafe override names before saving or generating Steam Launch Options previews.
- **Least privilege and privacy redaction (`crates/diagnostics`):** the manager runs without elevated privileges, keeps catalog parsing and downloads outside game processes, strips user paths, credentials, URL queries/fragments, emails, and sensitive keys from diagnostic logs and previewable support bundles, and omits credentials from preset exports, share codes, and sync folders.

## Planned adapter and payload safeguards

No runtime-verified game adapter or in-game payload is shipped (`support/compatibility.json` keeps `cells: []`, strictly fail-closed). Before any adapter enables modded launch or an in-game menu, it must enforce:

- Exact game/build/OS/CPU/runtime/loader/execution-environment matching with runtime-verified evidence in `support/compatibility.json`.
- Adapter-declared ownership manifests, version/hash or signature verification for loader and payload files, and rollback data for adapter-managed changes.
- Versioned `RuntimeHandshake` readiness confirmation before reporting modded launch success, verified clean exit, and fail-closed refusal on unknown, conflicting, protected, or unsupported targets.

## Out of scope

Waypoint will not bypass anti-cheat, DRM, signing, SIP, protected-process boundaries, or OS permissions. It will not offer stealth/undetected behavior, arbitrary process injection, or privilege escalation as a compatibility workaround.

## Reporting a vulnerability

No private security contact has been configured. Before public distribution, configure a private reporting channel. Until then, do not publish exploit details that could expose user data or enable abuse.
