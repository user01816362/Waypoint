# Windows release packaging

Windows releases contain a signed MSIX installer and a portable ZIP. Both are built and verified on a GitHub-hosted Windows x64 runner. The packaging script does not build the app; it consumes the existing MSBuild output and one unsigned MSIX intermediate.

## Inputs

The workflow must provide these common release variables:

| Variable | Required value |
|---|---|
| `WAYPOINT_RELEASE_PLATFORM` | `windows-x86_64` |
| `WAYPOINT_BUILD_TARGET` | `x86_64-pc-windows-msvc` |
| `WAYPOINT_COMMIT_SHA` | Full 40-character commit SHA |
| `WAYPOINT_OUTPUT_DIR` | Empty output directory, normally `dist/windows-x86_64` |

It must also provide these Windows build inputs:

| Variable | Required value |
|---|---|
| `WAYPOINT_WINDOWS_BUILD_DIR` | Exact MSBuild Release output directory, currently `platform/windows/x64/Release`. It must contain `Waypoint.exe`, `waypoint_desktop_ffi.dll`, and every app-local runtime file required by the portable app. |
| `WAYPOINT_WINDOWS_MSIX` | Full path to the one unsigned `.msix` file produced for this release. It must be under the workflow's temporary MSIX output directory, normally `dist/windows-msix/`. |

The release job must use a production MSIX Publisher identity that exactly matches both the package manifest and the certificate subject. The manifest package name must be `Waypoint.Desktop`, and its version must equal the Cargo workspace version with a fourth numeric component (for example, Cargo `0.1.0` becomes MSIX `0.1.0.0`). The checked-in development Publisher is not accepted for a release. Before the release MSBuild invocation, CI must set the `Identity` element's `Publisher` to `WAYPOINT_WINDOWS_PUBLISHER` and its `Version` from the Cargo workspace version. These are manifest values; do not assume that a generic MSBuild property changes them.

The unsigned MSIX is generated from the hosted Windows build, with package signing explicitly disabled. The release build uses the MSBuild package output directory and sideload package mode, for example:

```powershell
msbuild platform/windows/WaypointWindows.vcxproj /m /restore `
  /p:Configuration=Release /p:Platform=x64 `
  /p:AppxPackage=true /p:AppxPackageSigningEnabled=false `
  /p:GenerateAppxPackageOnBuild=true /p:AppxBundle=Never `
  /p:UapAppxPackageBuildMode=SideloadOnly `
  /p:AppxPackageDir="$env:GITHUB_WORKSPACE\dist\windows-msix\" `
  "/p:WaypointRustLibrary=$env:GITHUB_WORKSPACE\target\x86_64-pc-windows-msvc\release\waypoint_desktop_ffi.dll"
```

The workflow must first update those two manifest attributes in the disposable checkout. It must not commit the production certificate identity to the repository. The script independently reads the generated MSIX manifest and rejects any mismatch.

After MSBuild, the workflow must find exactly one `.msix` in that output directory and set `WAYPOINT_WINDOWS_MSIX` to its full path. The script rejects an already-signed MSIX, a development Publisher, a version mismatch, a missing Rust DLL, or ambiguous/missing build inputs.

## Signing credentials

Provide production code-signing credentials through GitHub Actions secrets:

| Secret | Meaning |
|---|---|
| `WAYPOINT_WINDOWS_SIGNING_PFX_BASE64` | Base64 encoded production PFX containing the signing certificate and private key |
| `WAYPOINT_WINDOWS_SIGNING_PFX_PASSWORD` | PFX password |
| `WAYPOINT_WINDOWS_PUBLISHER` | Exact X.500 certificate subject and MSIX `Identity Publisher` value, such as the issuing publisher's full `CN=...` identity |
| `WAYPOINT_WINDOWS_PUBLISHER_THUMBPRINT` | Expected 40-character SHA-1 certificate thumbprint |

`WAYPOINT_WINDOWS_TIMESTAMP_URL` optionally selects an HTTPS RFC 3161 timestamp service. The default is `https://timestamp.acs.microsoft.com`. Missing credentials, an invalid PFX, an untrusted/expired/revoked certificate, a publisher or thumbprint mismatch, an unavailable signing tool, or an absent timestamp causes packaging to fail. There is no unsigned or ad-hoc fallback.

## Verification and output

The script signs Waypoint's `Waypoint.exe` and `waypoint_desktop_ffi.dll` with SHA-256 Authenticode and an RFC 3161 timestamp. It preserves vendor signatures on other bundled PE files and verifies each executable/DLL and timestamp rather than replacing its publisher identity. It signs the MSIX with the same production identity and timestamp. SignTool verification treats any failure or warning as a release failure.

The ZIP container itself is intentionally not Authenticode-signed. The script safely extracts it, rejects unsafe or duplicate paths, checks every entry digest against the staged source, and verifies the signatures and timestamps of contained PE files. The release workflow then adds GitHub build provenance/attestation to the published release assets. This distinction is recorded in `PACKAGE-METADATA.json`; the ZIP is never described as having an embedded container signature.

Only after both packages pass verification does the script write `PACKAGE-METADATA.json`. The release gate checks metadata and asset digests before publication. Final files are:

- `Waypoint-windows-x86_64.msix`
- `Waypoint-windows-x86_64.zip`
- `PACKAGE-METADATA.json`

See the current Microsoft guidance for [MSIX package signing](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview), [MSBuild packaging in CI](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/ci-for-winui3), and [SignTool usage and timestamp verification](https://learn.microsoft.com/en-us/windows/win32/seccrypto/using-signtool-to-sign-a-file). See also [release package formats](../../docs/release-packages.md).
