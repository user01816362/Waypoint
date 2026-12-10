# Windows desktop shell

Waypoint's Windows manager is a WinUI 3 desktop application written in C++/WinRT. Its controls, file dialogs, keyboard navigation, appearance, and accessibility tree use Windows UI APIs. The shell calls the shared Rust manager through the versioned ABI declared in [`../include/waypoint_core.h`](../include/waypoint_core.h); it does not implement profile storage or compatibility policy.

The project pins Windows App SDK 2.7.0 and C++/WinRT 3.1.261203.4, the stable versions confirmed on 2026-12-10. Recheck Microsoft's stable release notes before changing either dependency: [Windows App SDK stable channel](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/stable-channel), [Windows App SDK downloads](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads), [Microsoft C++/WinRT package](https://www.nuget.org/packages/Microsoft.Windows.CppWinRT/).

The project has English resources at [`Strings/en-US/Resources.resw`](Strings/en-US/Resources.resw); XAML-visible content uses `x:Uid`, and code-driven labels use the Windows App SDK `ResourceLoader`. Add a complete resource file for each supported language before advertising that language. Right-to-left flow direction follows the saved locale or Windows UI language.

## Build on GitHub Actions

Build on the maintained `windows-2025` hosted runner with Visual Studio 2026 C++ desktop, Windows App SDK/WinUI build support, and Windows SDK 10.0.26100.0. The version-specific `windows-2025-vs2026` label entered deprecation on 2026-12-01, so the workflow uses the maintained OS label. The job must first build the Rust workspace for `x86_64-pc-windows-msvc`, then pass the matching `waypoint_desktop_ffi.dll` to MSBuild. Current runner labels are listed in the [official runner image table](https://github.com/actions/runner-images/blob/main/README.md); the [Windows image migration notice](https://github.com/actions/runner-images/issues/15373) documents this label transition.

```powershell
msbuild platform/windows/WaypointWindows.vcxproj /m /restore `
  /p:Configuration=Release /p:Platform=x64 `
  /p:AppxPackage=false /p:WindowsPackageType=None `
  /p:WaypointRustLibrary="$env:GITHUB_WORKSPACE\target\x86_64-pc-windows-msvc\release\waypoint_desktop_ffi.dll"
```

`CopyWaypointRustCore` places that DLL beside `Waypoint.exe` and fails the build if the ABI artifact is missing. The compile job does not sign or publish an MSIX. Release packaging must use the real release publisher identity and signing certificate; the development manifest identity is not a release signature.

The shell currently implements supported manager-core profile actions, appearance settings, onboarding state controls, and redacted diagnostic preview/export. Mod installation, game launch, update execution, per-app accessibility overrides, and app-specific scaling remain unavailable until their shared contracts and implementations are complete. Their controls are disabled or show an explicit unavailable state. No game is currently runtime-verified.
