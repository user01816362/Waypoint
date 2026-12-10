# Security policy

**Status:** planned security boundaries. This is not a claim that the current scaffold has been security-tested.

## Scope and trust boundaries

Waypoint handles game files, third-party mod packages, local profiles, and a separate in-game payload. Treat these as distinct trust zones:

1. Catalog and package metadata are untrusted input.
2. Mod archives and their contents are untrusted third-party files.
3. The manager performs file operations only under a verified game/profile root.
4. The game payload executes inside the target game and can affect that process.

## Required safeguards

- Validate package identity, source, version, hashes/signatures when available, archive paths, file sizes, and destination paths.
- Canonicalize paths and reject traversal, symlink escape, unexpected executable/script payloads, and files outside the adapter's declared ownership manifest.
- Stage installs, retain a recovery manifest and backup, then commit only after validation. Roll back incomplete operations on failure or next launch.
- Run the manager without elevated privileges by default. Request a specific OS permission only for a narrowly scoped operation that requires it.
- Keep credentials out of profile exports, sync folders, logs, and support bundles.
- Show users package source, compatibility evidence, target files, and expected effects before applying changes.
- Keep downloads and catalog parsing out of the game process.
- Fail closed for unknown, conflicting, protected, or unsupported targets.

## Out of scope

Waypoint will not bypass anti-cheat, DRM, signing, SIP, protected-process boundaries, or OS permissions. It will not offer stealth/undetected behavior, arbitrary process injection, or privilege escalation as a compatibility workaround.

## Reporting a vulnerability

No private security contact has been configured. Before public distribution, configure a private reporting channel. Until then, do not publish exploit details that could expose user data or enable abuse.
