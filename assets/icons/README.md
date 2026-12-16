# Waypoint icon assets

`waypoint-icon.jpg` is the temporary square master supplied for Waypoint. The artwork is kept unchanged, with its black background and white mark. Platform-ready assets are kept in this directory: Linux hicolor PNGs, `windows/Waypoint.ico`, and `macos/Waypoint.icns`.

Windows MSIX tile assets (`StoreLogo.png`, `Square150x150Logo.png`, and `Square44x44Logo.png`) live in `platform/windows/Assets/` alongside `Package.appxmanifest`.

These files are application assets, not CI-only outputs. When the master changes, regenerate the platform files and commit them into this directory after review (and update the Windows MSIX tiles in `platform/windows/Assets/`). Installable packages must embed the matching platform icon. The supplied mark is temporary artwork and can be replaced without changing package configuration.
