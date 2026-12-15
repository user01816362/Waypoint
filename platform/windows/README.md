# Windows desktop shell

Waypoint's Windows manager is a WinUI 3 desktop application written in C++/WinRT. Its controls, file dialogs, keyboard navigation, appearance, and accessibility tree use Windows UI APIs. The shell calls the shared Rust manager through the versioned ABI declared in [`../include/waypoint_core.h`](../include/waypoint_core.h); it does not implement profile storage or compatibility policy.

The project uses Windows App SDK 2.7.2 and C++/WinRT 3.1.261203.4. Windows App SDK 2.7.2 is the latest stable release checked on 2026-12-11. The build uses Windows SDK 10.0.28000.0; the declared minimum runtime is Windows 11 26H2, build 26300. Keep calls to operating-system APIs within that runtime baseline; do not add availability checks or older-system fallbacks. Review Microsoft's stable release notes before changing either dependency: [Windows App SDK stable channel](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/stable-channel), [Windows App SDK downloads](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads), [Microsoft C++/WinRT package](https://www.nuget.org/packages/Microsoft.Windows.CppWinRT/).

The project has English resources at [`Strings/en-US/Resources.resw`](Strings/en-US/Resources.resw); XAML-visible content uses `x:Uid`, and code-driven labels use the Windows App SDK `ResourceLoader`. Add a complete resource file for each supported language before advertising that language. Right-to-left flow direction follows the saved locale or Windows UI language.

## Build on GitHub Actions

Build on the maintained `windows-2025` hosted runner with Visual Studio 2026 C++ desktop and Windows App SDK/WinUI build support. The workflow installs Microsoft's stable Windows SDK 10.0.28000.0 and targets Windows 11 26H2 (build 26300) directly. The job first builds the Rust workspace for `x86_64-pc-windows-msvc`, then passes the matching `waypoint_desktop_ffi.dll` to MSBuild. Current runner labels are listed in the [official runner image table](https://github.com/actions/runner-images/blob/main/README.md); the [Windows image migration notice](https://github.com/actions/runner-images/issues/15373) documents the label transition.

```powershell
msbuild platform/windows/WaypointWindows.vcxproj /m /restore `
  /p:Configuration=Release /p:Platform=x64 `
  /p:AppxPackage=false /p:WindowsPackageType=None `
  /p:WaypointRustLibrary="$env:GITHUB_WORKSPACE\target\x86_64-pc-windows-msvc\release\waypoint_desktop_ffi.dll"
```

`CopyWaypointRustCore` places that DLL beside `Waypoint.exe` and fails the build if the ABI artifact is missing. The compile job does not sign or publish an MSIX. Nightly and stable packages are intentionally unsigned; the release metadata reports that accurately. Windows may require an explicit test-package installation command, and the portable ZIP may trigger SmartScreen warnings.

See the [root README](../../README.md#development-status) for the canonical cross-platform implementation status. On Windows, the shell applies `MicaBackdrop`, a themed root `Grid` (`ThemeRoot`), native `AppWindowTitleBar.PreferredTheme`, and themed re-entrancy-guarded `ContentDialog`s so sidebar, titlebar, and dialogs stay synchronized across System, Light, and Dark modes. Core IPC runs asynchronously off the UI thread, Mods uses native `SelectorBar` and optimistic `ToggleSwitch` rows, and discovery includes Steam, Windows Epic Launcher manifests, optional Heroic records, and manual folders. No game adapter is runtime-verified yet, so modded launch and game-directory installs remain unavailable.
