# Linux packaging

This directory will own the declared Linux packaging targets and release bundle assembly for the GTK 4 shell. `package.sh` must build/package on the GitHub-hosted Linux runner and write installable files plus `PACKAGE-METADATA.json` under `dist/linux-x86_64/`. Metadata records runner target, source commit, signature state, and each package file's SHA-256. Name supported distributions or Flatpak runtime baselines and test each package on its stated runtime; do not infer universal Linux support.
