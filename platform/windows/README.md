# Windows desktop shell

Waypoint's Windows manager is a WinUI 3 desktop application written in C++/WinRT. Its controls, file dialogs, keyboard navigation, appearance, and accessibility tree use Windows UI APIs. The shell calls the shared Rust manager through the versioned C ABI v6 declared in [`../include/waypoint_core.h`](../include/waypoint_core.h); it does not implement profile storage or compatibility policy.

The project uses Windows App SDK `2.7.2` and C++/WinRT `3.1.261203.4` (checked on 2026-12-11). The build uses Windows SDK `10.0.28000.0`; the declared minimum runtime is Windows 11 26H2 (`10.0.26300.0+`). Keep calls to operating-system APIs within that runtime baseline; do not add availability checks or older-system fallbacks. The C++ project enforces `/W4 /WX` (`Level4` and `TreatWarningAsError`). Review Microsoft's stable release notes before changing either dependency: [Windows App SDK stable channel](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/stable-channel), [Windows App SDK downloads](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads), and [Microsoft C++/WinRT package](https://www.nuget.org/packages/Microsoft.Windows.CppWinRT/).

English resources live at [`Strings/en-US/Resources.resw`](Strings/en-US/Resources.resw); XAML-visible content uses `x:Uid`, and code-driven labels use the Windows App SDK `ResourceLoader`. CI verifies 100% coverage of all **29** `ManagerError_<code>` keys and **103** `Activity*` keys referenced by `Activity/Diagnostics.cpp` (see the [localization guide](../../docs/development/localization.md)). Right-to-left flow direction follows the saved locale or Windows UI language.

## Source layout

```text
platform/windows/
├── MainWindow.xaml / MainWindow.xaml.cpp   # Shell layout, workspace chrome, AppWindow.Closing & theme sync
├── CoreClient.h / CoreClient.cpp           # Versioned C ABI v6 client
├── NativeFileDialogs.h / .cpp              # Win32 COM open/save/folder pickers
├── WindowSupport.h                         # Helpers, OneDrive-safe atomic file I/O, RTL checks
├── Library/                                # Installations, game cards, discovery, launch options
├── Profiles/                               # Presets, scope, share codes, bundles, history, folder sync
├── Mods/                                   # Installed mods, DnD import, load order, toggles, health, deploy
├── Catalogs/                               # Sources, search, install plans, active downloads
├── Configuration/                          # .cfg/.ini typed forms, raw text, JSON editor, unsaved guards
├── Activity/                               # Diagnostics & Recovery, localized activity log, support bundle
├── Settings/                               # Preferences, updates, staged-update recovery, shortcuts
├── Strings/en-US/Resources.resw            # CI-verified English MRT Core string table
└── Tests/Navigation.ps1                    # Hosted UI Automation navigation smoke test
```

## Implemented shell behavior

- **Game-scoped workspace and appearance:** `NavigationView` (`Library`, active-game `Mods` / `Presets` / `Configuration`, and `Settings` with a `SelectorBar` switching General, Shortcuts, and Diagnostics & Recovery), `WorkspaceHeaderStrip` context switcher, `HeaderDownloadsButton` flyout, and an auto-surfacing `GlobalRecoveryInfoBar`. `MicaBackdrop`, `ThemeRoot` (`ActualThemeChanged`), `AppWindowTitleBar.PreferredTheme`, and themed re-entrancy-guarded `ContentDialog`s keep surfaces synchronized across System, Light, and Dark modes. Core IPC runs asynchronously off the UI thread.
- **Mods, deployment, and inspectors:** native drag-and-drop archive import (`ModsDropOverlay`), `ListView` drag-and-drop and keyboard load-order reordering, `SelectorBar` section tabs, optimistic `ToggleSwitch` rows with dependency cascade previews, trailing `SplitView` detail inspectors with collapsed Technical Details, Preset Health Doctor, and optional user-confirmed transactional game-folder deployment, verification, vanilla restore, and interrupted-deployment recovery.
- **Configuration, storage, and safe file I/O:** lossless `.cfg`/`.ini` typed forms and Raw Text editor, `waypoint.config.json` support, 3-way Save/Discard/Cancel unsaved-change guards including `AppWindow.Closing`, offline `waypoint-profile:v1:` share codes, portable bundles, storage cleanup, staged app-update recovery, and OneDrive-safe atomic I/O in `WindowSupport.h` (`IsNameSurrogateReparsePoint`, `FlushFileBuffers`, and `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`). Discovery includes Steam, Windows Epic Launcher manifests, optional Heroic records, and manual folders.

## Build on GitHub Actions

Build on the maintained `windows-2025` hosted runner with Visual Studio C++ desktop and WinUI build tools. The workflow installs Microsoft's stable Windows SDK `10.0.28000.0` and targets Windows 11 26H2 (`10.0.26300.0`) directly. After building the Rust workspace for `x86_64-pc-windows-msvc`, every run executes the unpackaged portable MSBuild pass:

```powershell
$rustLibrary = Join-Path $env:GITHUB_WORKSPACE "target/x86_64-pc-windows-msvc/release/waypoint_desktop_ffi.dll"
msbuild platform/windows/WaypointWindows.vcxproj /m /restore `
  /p:WindowsTargetPlatformVersion=10.0.28000.0 `
  /p:WindowsTargetPlatformMinVersion=10.0.26300.0 `
  /p:Configuration=Release /p:Platform=x64 `
  /p:AppxPackage=false /p:WindowsPackageType=None /p:WindowsAppSDKSelfContained=true `
  "/p:WaypointRustLibrary=$rustLibrary"
```

`CopyWaypointRustCore` stages `waypoint_desktop_ffi.dll` beside `Waypoint.exe` and fails the build if the ABI artifact is missing. Every run then exercises the built executable through the UI Automation navigation smoke test ([`Tests/Navigation.ps1`](Tests/Navigation.ps1)). When package publication is requested, the workflow runs a second MSBuild pass with `/p:WindowsPackageType=MSIX /p:AppxPackage=true /p:AppxPackageSigningEnabled=false` using a disposable unsigned-test manifest Publisher OID before calling `packaging/windows/package.ps1` (see [Windows release packaging](../../packaging/windows/README.md) and [release packages](../../docs/release-packages.md)). Current runner labels are listed in the [official runner image table](https://github.com/actions/runner-images/blob/main/README.md); the [Windows image migration notice](https://github.com/actions/runner-images/issues/15373) documents the label transition.

## Current status boundary

See the [root README](../../README.md#development-status) for the canonical cross-platform implementation status. Optional user-confirmed transactional game-folder deployment, verification, vanilla restore, and recovery are implemented in source; no game adapter is runtime-verified yet, so verified modded launch and the in-game menu remain unavailable.
