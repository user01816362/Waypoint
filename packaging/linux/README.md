# Linux packaging

The Linux nightly and stable packages are unsigned `x86_64` `.AppImage` and `.tar.zst` bundles produced by [`packaging/linux/package.sh`](package.sh) inside a digest-pinned Canonical `ubuntu:26.10` container on the GitHub-hosted `ubuntu-26.04` runner. The GTK shell is compiled against GTK `4.24` and libadwaita `1.10`; Ubuntu `26.10` is the declared Linux baseline. Packages have no GPG signature; the release workflow publishes `SHA256SUMS` and attaches a GitHub build-provenance attestation when repository visibility and plan support it.

Do not create `.deb` or `.rpm` packages until their supported distribution/version and test evidence are added to the compatibility record.

## Inputs

Run [`packaging/linux/package.sh`](package.sh) only inside the hosted `x86_64` Ubuntu build container after the GTK release build (`target/x86_64-unknown-linux-gnu/release/waypoint`) succeeds.

| Variable | Required value |
|---|---|
| `WAYPOINT_RELEASE_PLATFORM` | `linux-x86_64` |
| `WAYPOINT_BUILD_TARGET` | `x86_64-unknown-linux-gnu` |
| `WAYPOINT_COMMIT_SHA` | Full 40-character commit SHA |
| `WAYPOINT_OUTPUT_DIR` | Empty output directory (script fails if non-empty to prevent stale artifacts) |
| `APPIMAGETOOL_RUNTIME_FILE` | Path to checksum-verified AppImage Type 2 `runtime-x86_64` (`20251108`) |
| `WAYPOINT_APPRUN_BINARY` | Path to checksum-verified `AppRun-Release-x86_64` (`v2.0.0`) |
| `WAYPOINT_APPRUN_HOOKS` | Path to checksum-verified `libapprun_hooks-Release-x86_64.so` (`v2.0.0`) |

The hosted workflow also pre-installs checksum-pinned `appimage-builder` `1.1.0` and `appimagetool` `1.9.1` on `PATH` so packaging never downloads unpinned tools during a release run.

## AppDir staging and outputs

`packaging/linux/package.sh` performs the following steps:

1. Verifies the compiled `waypoint` binary is an `x86_64` ELF executable with no unresolved `ldd` shared libraries.
2. Stages `AppDir/` with `usr/bin/waypoint`, `waypoint.png` (`256×256` hicolor icon), `usr/share/applications/waypoint.desktop`, and compiled GNU gettext catalogs (`usr/share/locale/<locale>/LC_MESSAGES/waypoint.mo` for every locale in `platform/linux/po/LINGUAS`, see the [localization guide](../../docs/development/localization.md)).
3. Maps linked Ubuntu runtime libraries via `dpkg-query` and bundles required GTK, libadwaita, GLib schema, and icon-theme files from the signed Ubuntu packages (`libgtk-4-1`, `libgtk-4-common`, `adwaita-icon-theme`, `hicolor-icon-theme`, and transitive dependencies) while excluding host libc, compiler, display, GPU, Wayland, and X11 libraries (`libc6`, `libgcc-s1`, `libstdc++*`, `libgl*`, `libegl*`, `libvulkan*`, `libdrm*`, `libgbm*`, `libwayland-*`, `libx11-*`, `libxcb*`, `mesa-*`).
4. Runs `appimage-builder` with the cached pinned Type 2 runtime and `AppRun` v2.0.0 assets to produce `Waypoint-linux-x86_64.AppImage` and `AppDir/AppRun`.
5. Archives the staged `AppDir/` into a reproducible `Waypoint-linux-x86_64.tar.zst` pinned to the source commit timestamp (`--sort=name`, `--mtime`, `--owner=0`, `--group=0`, `--numeric-owner`) and atomically writes `PACKAGE-METADATA.json` with SHA-256 digests and `signature_status: unsigned`.

Final files:

- `Waypoint-linux-x86_64.AppImage` (unsigned portable AppImage)
- `Waypoint-linux-x86_64.tar.zst` (unsigned reproducible `AppDir/` archive)
- `PACKAGE-METADATA.json`

## Use the packages

Verify the downloaded file against `SHA256SUMS` before running it:

- **AppImage:** make `Waypoint-linux-x86_64.AppImage` executable (`chmod +x`) and run it directly (or pass `--appimage-extract-and-run` where FUSE is unavailable).
- **Portable `.tar.zst`:** extract `Waypoint-linux-x86_64.tar.zst` (`tar --zstd -xf`) and launch `AppDir/AppRun`.

See also [release packages](../../docs/release-packages.md).
