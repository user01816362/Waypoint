# Windows release packaging

Windows release assets are unsigned. The GitHub-hosted Windows x64 job packages a test-only unsigned MSIX and a portable ZIP; no code-signing certificate, timestamp service, or signing secret is used. SHA-256 hashes and GitHub build provenance provide integrity and build-origin information, not publisher authenticity.

## Inputs

The workflow provides these common release variables:

| Variable | Required value |
|---|---|
| `WAYPOINT_RELEASE_PLATFORM` | `windows-x86_64` |
| `WAYPOINT_BUILD_TARGET` | `x86_64-pc-windows-msvc` |
| `WAYPOINT_COMMIT_SHA` | Full 40-character commit SHA |
| `WAYPOINT_OUTPUT_DIR` | Empty output directory, normally `dist/windows-x86_64` |

It also provides these Windows build inputs:

| Variable | Required value |
|---|---|
| `WAYPOINT_WINDOWS_BUILD_DIR` | MSBuild Release output containing `Waypoint.exe`, `waypoint_desktop_ffi.dll`, and every app-local runtime file required by the portable app. |
| `WAYPOINT_WINDOWS_MSIX` | Path to the one unsigned `.msix` produced by the hosted Windows build. |

The MSIX identity name must be `Waypoint.Desktop`, its version must match the Cargo workspace version with a fourth numeric component (for example, `0.1.0` becomes `0.1.0.0`), and its Publisher must include Microsoft's unsigned-package OID:

```text
OID.2.25.311729368913984317654407730594956997722=1
```

The workflow must put that OID in the disposable manifest used to create the unsigned MSIX. The package script checks the generated and final package identities. This special identity is for unsigned test packages; it must be removed if Waypoint later switches to signed MSIX distribution.

## Use the packages

- **Portable ZIP:** extract the ZIP and run `Waypoint.exe` from the extracted directory. The ZIP includes the Rust core DLL and app-local runtime files. Because the binaries are unsigned, Windows may show security warnings.
- **Unsigned MSIX:** this is a Windows 11 testing package, not a normal consumer installer. Microsoft's unsigned-package flow requires the special Publisher OID and `Add-AppxPackage -Path .\Waypoint-windows-x86_64.msix -AllowUnsigned`. Since the app package contains executable content, install it from an elevated PowerShell session. Windows only allows this route for testing; do not represent it as broadly deployable.

## Package verification and output

The script rejects missing or ambiguous build inputs, reparse-point files, non-x64 application binaries, version or package-identity mismatches, and unsafe or duplicate ZIP entry paths. It extracts the generated ZIP into a temporary directory and compares each entry digest with its source. It records a SHA-256 digest for every release file. It does not claim that an unsigned file has a platform signature.

Only after the MSIX identity and portable ZIP contents pass validation does the script write `PACKAGE-METADATA.json`. The release checker validates the exact package file list and SHA-256 values. GitHub provenance is attached separately by the release workflow.

Final files:

- `Waypoint-windows-x86_64.msix` (unsigned Windows 11 test package)
- `Waypoint-windows-x86_64.zip` (unsigned portable package)
- `PACKAGE-METADATA.json`

Microsoft references: [Create an unsigned MSIX package](https://learn.microsoft.com/windows/msix/package/unsigned-package), [MSIX package signing overview](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview), and [MSBuild packaging in CI](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/ci-for-winui3). See also [release package formats](../../docs/release-packages.md).
