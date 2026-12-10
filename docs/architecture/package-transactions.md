# Package transactions and recovery

**Status:** local ZIP review, bounded extraction, digest verification, immutable version staging, ownership validation, and store-only uninstall are implemented in `crates/packages`. The crash journal, backups, game-directory commit/rollback, dependency resolution, and adapter-specific loader transactions are not implemented. Current package storage never writes to a game directory.

## Install/update transaction

1. Resolve the selected package version, source, compatibility, dependencies, and expected file list.
2. Download into a temporary staging directory outside the game installation.
3. Verify package identity, expected hash/signature when available, size limits, archive entries, and destination ownership.
4. Reject path traversal, absolute paths, symlink escapes, unexpected file types, and writes outside the selected profile/game root.
5. Write a transaction journal and back up the files Waypoint owns or will replace.
6. Commit the staged files, verify the committed inventory, and mark the operation complete.
7. On failure, restore the previous inventory and preserve an error report. On next start, detect unfinished journals and offer the recovery action.

## Ownership and uninstall

Waypoint removes only files listed in its ownership manifest. If a file changed outside Waypoint after installation, do not overwrite or delete it silently; show a conflict and offer a backup/restore choice.

## Recovery guarantees

- Restoring the original game state uses the adapter's explicit ownership manifest and backup baseline.
- Recovery previews affected files before destructive operations.
- User data and save files are not part of mod-file rollback by default.
- If rollback cannot complete, mark `recovery-required`, preserve remaining backups, and provide actionable diagnostics.

## Download trust

Catalog metadata is untrusted input. Show source and author, validate declared identity, preserve hashes, and report missing signatures instead of implying verification. Do not run scripts or installers from archives inside the manager process.
