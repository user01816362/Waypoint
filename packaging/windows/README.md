# Windows packaging

This directory will own Windows installer/package scripts, signing configuration references, and release bundle assembly for the WinUI 3 shell. `package.ps1` must build/package on the GitHub-hosted Windows runner and write installable files plus `PACKAGE-METADATA.json` under `dist/windows-x86_64/`. Metadata records the runner target, source commit, signature state, and each package file's SHA-256. Keep credentials in GitHub secrets; do not commit signing keys or locally built binaries.
