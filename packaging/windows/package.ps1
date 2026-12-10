[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Stop-Package([string]$Message) {
    throw "Windows packaging failed: $Message"
}

function Get-RequiredEnvironment([string]$Name) {
    $value = [Environment]::GetEnvironmentVariable($Name)
    if ([string]::IsNullOrWhiteSpace($value)) {
        Stop-Package "required environment variable is missing: $Name"
    }
    return $value
}

function Resolve-RepositoryPath([string]$PathValue, [string]$Description) {
    if ([string]::IsNullOrWhiteSpace($PathValue)) {
        Stop-Package "$Description is required"
    }
    if ([IO.Path]::IsPathRooted($PathValue)) {
        return [IO.Path]::GetFullPath($PathValue)
    }
    return [IO.Path]::GetFullPath((Join-Path $script:repoRoot $PathValue))
}

function Get-WorkspaceVersion([string]$CargoPath) {
    $cargo = [IO.File]::ReadAllText($CargoPath)
    $section = [regex]::Match($cargo, '(?ms)^\[workspace\.package\]\s*$(.*?)(?=^\[|\z)')
    if (-not $section.Success) {
        Stop-Package 'Cargo.toml has no [workspace.package] section'
    }
    $versionMatch = [regex]::Match($section.Groups[1].Value, '(?m)^version\s*=\s*"([^"]+)"\s*$')
    if (-not $versionMatch.Success -or $versionMatch.Groups[1].Value -notmatch '^\d+\.\d+\.\d+$') {
        Stop-Package 'Cargo workspace version must be a numeric semantic version such as 1.2.3 for Windows package identity'
    }
    return $versionMatch.Groups[1].Value
}

function Read-MsixIdentity([string]$PackagePath) {
    $stream = [IO.File]::OpenRead($PackagePath)
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Read, $false)
        try {
            $entries = @($archive.Entries | Where-Object { $_.FullName -ieq 'AppxManifest.xml' })
            if ($entries.Count -ne 1) {
                Stop-Package 'MSIX must contain exactly one root AppxManifest.xml'
            }
            $reader = [IO.StreamReader]::new($entries[0].Open(), [Text.Encoding]::UTF8, $true)
            try {
                [xml]$manifest = $reader.ReadToEnd()
            }
            finally {
                $reader.Dispose()
            }
            $identity = $manifest.SelectSingleNode("/*[local-name()='Package']/*[local-name()='Identity']")
            if ($null -eq $identity) {
                Stop-Package 'MSIX manifest is missing Package/Identity'
            }
            return [pscustomobject]@{
                Name = $identity.GetAttribute('Name')
                Publisher = $identity.GetAttribute('Publisher')
                Version = $identity.GetAttribute('Version')
            }
        }
        finally {
            $archive.Dispose()
        }
    }
    finally {
        $stream.Dispose()
    }
}

function Get-PeInfo([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $reader = [IO.BinaryReader]::new($stream)
        if ($stream.Length -lt 64) { return $null }
        $stream.Position = 0x3c
        $peOffset = [int64]$reader.ReadUInt32()
        if ($peOffset -lt 64 -or $peOffset + 24 -gt $stream.Length) { return $null }
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550) { return $null }
        $machine = $reader.ReadUInt16()
        $stream.Position = $peOffset + 6
        $sectionCount = $reader.ReadUInt16()
        $stream.Position = $peOffset + 20
        $optionalHeaderSize = $reader.ReadUInt16()
        $optionalHeaderOffset = $peOffset + 24
        if ($optionalHeaderSize -lt 2 -or $optionalHeaderOffset + $optionalHeaderSize -gt $stream.Length) {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }

        $stream.Position = $optionalHeaderOffset
        $optionalHeaderMagic = $reader.ReadUInt16()
        if ($optionalHeaderMagic -eq 0x010b) {
            $numberOfDirectoriesOffset = 92
            $dataDirectoriesOffset = 96
        }
        elseif ($optionalHeaderMagic -eq 0x020b) {
            $numberOfDirectoriesOffset = 108
            $dataDirectoriesOffset = 112
        }
        else {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }

        if ($optionalHeaderSize -lt ($numberOfDirectoriesOffset + 4)) {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }
        $stream.Position = $optionalHeaderOffset + $numberOfDirectoriesOffset
        $directoryCount = $reader.ReadUInt32()
        if ($directoryCount -lt 15 -or $optionalHeaderSize -lt ($dataDirectoriesOffset + (15 * 8))) {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }

        # IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR is directory 14. Its RVA points
        # to IMAGE_COR20_HEADER, whose Flags identify IL-only and 32-bit-only code.
        $cliDirectoryOffset = $optionalHeaderOffset + $dataDirectoriesOffset + (14 * 8)
        $stream.Position = $cliDirectoryOffset
        $cliHeaderRva = $reader.ReadUInt32()
        $cliHeaderSize = $reader.ReadUInt32()
        if ($cliHeaderRva -eq 0 -or $cliHeaderSize -lt 20 -or $sectionCount -gt 96) {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }

        $sectionTableOffset = $optionalHeaderOffset + $optionalHeaderSize
        if ($sectionTableOffset + ([int64]$sectionCount * 40) -gt $stream.Length) {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }
        $cliHeaderFileOffset = $null
        for ($index = 0; $index -lt $sectionCount; $index++) {
            $sectionOffset = $sectionTableOffset + ([int64]$index * 40)
            $stream.Position = $sectionOffset + 8
            $virtualSize = [uint64]$reader.ReadUInt32()
            $virtualAddress = [uint64]$reader.ReadUInt32()
            $rawSize = [uint64]$reader.ReadUInt32()
            $rawOffset = [uint64]$reader.ReadUInt32()
            $mappedSize = [Math]::Max($virtualSize, $rawSize)
            $rva = [uint64]$cliHeaderRva
            if ($rva -ge $virtualAddress -and $rva -lt ($virtualAddress + $mappedSize)) {
                $delta = $rva - $virtualAddress
                if ($delta + 20 -le $rawSize) {
                    $candidate = $rawOffset + $delta
                    if ($candidate + 20 -le [uint64]$stream.Length) {
                        $cliHeaderFileOffset = [int64]$candidate
                    }
                }
                break
            }
        }
        if ($null -eq $cliHeaderFileOffset) {
            return [pscustomobject]@{ Machine = $machine; IsManagedAnyCpu = $false }
        }

        $stream.Position = $cliHeaderFileOffset + 16
        $cliFlags = $reader.ReadUInt32()
        $ilOnly = ($cliFlags -band 0x00000001) -ne 0
        $requires32Bit = ($cliFlags -band 0x00000002) -ne 0
        $prefers32Bit = ($cliFlags -band 0x00020000) -ne 0
        return [pscustomobject]@{
            Machine = $machine
            IsManagedAnyCpu = ($machine -eq 0x014c) -and $ilOnly -and -not $requires32Bit -and -not $prefers32Bit
        }
    }
    finally {
        $stream.Dispose()
    }
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Copy-ZipEntriesSafely([string]$ZipPath, [string]$Destination) {
    $stream = [IO.File]::OpenRead($ZipPath)
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Read, $false)
        try {
            $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
            foreach ($entry in $archive.Entries) {
                $entryName = $entry.FullName.Replace('\', '/')
                if ([string]::IsNullOrWhiteSpace($entryName) -or $entryName.StartsWith('/') -or $entryName.Contains(':') -or $entryName -match '(^|/)\.\.?(/|$)') {
                    Stop-Package "portable ZIP contains an unsafe entry path: $($entry.FullName)"
                }
                if (-not $names.Add($entryName)) {
                    Stop-Package "portable ZIP contains duplicate entry paths: $entryName"
                }
                $destinationPath = [IO.Path]::GetFullPath((Join-Path $Destination ($entryName.Replace('/', [IO.Path]::DirectorySeparatorChar))))
                $rootPrefix = [IO.Path]::GetFullPath($Destination).TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
                if (-not $destinationPath.StartsWith($rootPrefix, [StringComparison]::OrdinalIgnoreCase)) {
                    Stop-Package "portable ZIP entry escapes its extraction directory: $entryName"
                }
                if ($entry.FullName.EndsWith('/')) {
                    [IO.Directory]::CreateDirectory($destinationPath) | Out-Null
                    continue
                }
                [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destinationPath)) | Out-Null
                $inputStream = $entry.Open()
                try {
                    $outputStream = [IO.File]::Create($destinationPath)
                    try { $inputStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
                }
                finally { $inputStream.Dispose() }
            }
        }
        finally {
            $archive.Dispose()
        }
    }
    finally {
        $stream.Dispose()
    }
}

$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$releasePlatform = Get-RequiredEnvironment 'WAYPOINT_RELEASE_PLATFORM'
$buildTarget = Get-RequiredEnvironment 'WAYPOINT_BUILD_TARGET'
$outputDirectoryValue = Get-RequiredEnvironment 'WAYPOINT_OUTPUT_DIR'
$commitSha = Get-RequiredEnvironment 'WAYPOINT_COMMIT_SHA'
$buildDirectoryValue = Get-RequiredEnvironment 'WAYPOINT_WINDOWS_BUILD_DIR'
$msixValue = Get-RequiredEnvironment 'WAYPOINT_WINDOWS_MSIX'

if ($releasePlatform -cne 'windows-x86_64') { Stop-Package 'WAYPOINT_RELEASE_PLATFORM must be windows-x86_64' }
if ($buildTarget -cne 'x86_64-pc-windows-msvc') { Stop-Package 'WAYPOINT_BUILD_TARGET must be x86_64-pc-windows-msvc' }
if ($commitSha -notmatch '^[0-9a-fA-F]{40}$') { Stop-Package 'WAYPOINT_COMMIT_SHA must be a full 40-character commit SHA' }
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { Stop-Package 'Windows packaging must run on a GitHub-hosted Windows runner' }
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne [Runtime.InteropServices.Architecture]::X64) {
    Stop-Package 'Windows packaging requires an x64 runner'
}

$buildDirectory = Resolve-RepositoryPath $buildDirectoryValue 'WAYPOINT_WINDOWS_BUILD_DIR'
$msixInput = Resolve-RepositoryPath $msixValue 'WAYPOINT_WINDOWS_MSIX'
$outputDirectory = Resolve-RepositoryPath $outputDirectoryValue 'WAYPOINT_OUTPUT_DIR'
if (-not (Test-Path -LiteralPath $buildDirectory -PathType Container)) { Stop-Package "MSBuild release output directory is missing: $buildDirectory" }
if (-not (Test-Path -LiteralPath $msixInput -PathType Leaf)) { Stop-Package "MSBuild unsigned MSIX output is missing: $msixInput" }
if ([IO.Path]::GetExtension($msixInput) -ine '.msix') { Stop-Package 'WAYPOINT_WINDOWS_MSIX must point to a single .msix file' }
if ([IO.File]::GetAttributes($msixInput) -band [IO.FileAttributes]::ReparsePoint) { Stop-Package 'MSBuild MSIX input must not be a symbolic link or reparse point' }

$executablePath = Join-Path $buildDirectory 'Waypoint.exe'
$coreDllPath = Join-Path $buildDirectory 'waypoint_desktop_ffi.dll'
foreach ($requiredFile in @($executablePath, $coreDllPath)) {
    if (-not (Test-Path -LiteralPath $requiredFile -PathType Leaf)) { Stop-Package "required MSBuild release output is missing: $requiredFile" }
    if ([IO.File]::GetAttributes($requiredFile) -band [IO.FileAttributes]::ReparsePoint) { Stop-Package "release output must not be a symbolic link or reparse point: $requiredFile" }
    $peInfo = Get-PeInfo $requiredFile
    if ($null -eq $peInfo -or $peInfo.Machine -ne 0x8664) { Stop-Package "release output is not an x64 PE image: $requiredFile" }
}

$cargoVersion = Get-WorkspaceVersion (Join-Path $repoRoot 'Cargo.toml')
$msixVersion = "$cargoVersion.0"
$unsignedPublisherOid = 'OID.2.25.311729368913984317654407730594956997722=1'
$msixIdentity = Read-MsixIdentity $msixInput
if ($msixIdentity.Version -cne $msixVersion) {
    Stop-Package "MSIX version '$($msixIdentity.Version)' does not match workspace package version '$msixVersion'"
}
if ([string]::IsNullOrWhiteSpace($msixIdentity.Name)) { Stop-Package 'MSIX identity name is empty' }
if ($msixIdentity.Name -cne 'Waypoint.Desktop') { Stop-Package "unexpected MSIX identity name: $($msixIdentity.Name)" }
if ($msixIdentity.Publisher -notmatch [regex]::Escape($unsignedPublisherOid) + '$') {
    Stop-Package "unsigned MSIX Publisher must end with '$unsignedPublisherOid' so Windows recognizes the test-only unsigned package"
}

if (-not (Test-Path -LiteralPath $outputDirectory -PathType Container)) {
    [IO.Directory]::CreateDirectory($outputDirectory) | Out-Null
}
if (Get-ChildItem -LiteralPath $outputDirectory -Force | Select-Object -First 1) {
    Stop-Package "package output directory must be empty to prevent stale artifacts: $outputDirectory"
}

$runTemp = [Environment]::GetEnvironmentVariable('RUNNER_TEMP')
if ([string]::IsNullOrWhiteSpace($runTemp)) { $runTemp = [IO.Path]::GetTempPath() }
$tempDirectory = Join-Path $runTemp ("waypoint-windows-package-" + [Guid]::NewGuid().ToString('N'))
$zipRoot = Join-Path $tempDirectory 'portable'
$zipPath = Join-Path $tempDirectory 'Waypoint-windows-x86_64.zip'
$finalMsixName = 'Waypoint-windows-x86_64.msix'
$finalZipName = 'Waypoint-windows-x86_64.zip'
$finalMsix = Join-Path $outputDirectory $finalMsixName
$finalZip = Join-Path $outputDirectory $finalZipName
$extractDirectory = Join-Path $tempDirectory 'zip-verified'
[IO.Directory]::CreateDirectory($tempDirectory) | Out-Null

try {
    # Keep all app-local runtime files; exclude only build intermediates and credentials.
    $excludedExtensions = @('.pdb', '.ilk', '.obj', '.lib', '.exp', '.map', '.tlog', '.log', '.cache', '.msix', '.msixbundle', '.appx', '.appxbundle', '.appxupload', '.appxsym', '.pfx', '.cer')
    $buildFiles = @(
        Get-ChildItem -LiteralPath $buildDirectory -File -Recurse -Force |
            Where-Object { $excludedExtensions -notcontains $_.Extension.ToLowerInvariant() }
    )
    if ($buildFiles.Count -lt 2) { Stop-Package 'MSBuild release output has no portable runtime file set' }
    foreach ($file in $buildFiles) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { Stop-Package "release output contains a reparse-point file: $($file.FullName)" }
        $relative = [IO.Path]::GetRelativePath($buildDirectory, $file.FullName)
        if ($relative.StartsWith('..') -or [IO.Path]::IsPathRooted($relative)) { Stop-Package "release output escapes its build directory: $relative" }
    }

    [IO.Directory]::CreateDirectory($zipRoot) | Out-Null
    $portableFiles = [Collections.Generic.List[object]]::new()
    $peFiles = @($buildFiles | Where-Object { $_.Extension -in @('.exe', '.dll') })
    if (-not ($peFiles | Where-Object { $_.Name -ceq 'Waypoint.exe' })) { Stop-Package 'portable output is missing Waypoint.exe' }
    if (-not ($peFiles | Where-Object { $_.Name -ceq 'waypoint_desktop_ffi.dll' })) { Stop-Package 'portable output is missing waypoint_desktop_ffi.dll' }
    foreach ($file in $buildFiles) {
        $relative = [IO.Path]::GetRelativePath($buildDirectory, $file.FullName)
        $destination = Join-Path $zipRoot $relative
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
        Copy-Item -LiteralPath $file.FullName -Destination $destination
        $portableFiles.Add([pscustomobject]@{ RelativePath = $relative; Path = $destination })
    }

    foreach ($file in $portableFiles | Where-Object { [IO.Path]::GetExtension($_.Path) -in @('.exe', '.dll') }) {
        $peInfo = Get-PeInfo $file.Path
        if ($null -eq $peInfo -or ($peInfo.Machine -ne 0x8664 -and -not $peInfo.IsManagedAnyCpu)) {
            $machine = if ($null -eq $peInfo) { 'not a valid PE image' } else { '0x{0:x4}' -f $peInfo.Machine }
            Stop-Package "portable runtime includes an incompatible PE image ($machine): $($file.RelativePath)"
        }
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory(
        $zipRoot,
        $zipPath,
        [IO.Compression.CompressionLevel]::Optimal,
        $false
    )
    if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf) -or (Get-Item -LiteralPath $zipPath).Length -le 0) {
        Stop-Package 'portable ZIP creation failed'
    }
    [IO.Directory]::CreateDirectory($extractDirectory) | Out-Null
    Copy-ZipEntriesSafely $zipPath $extractDirectory
    foreach ($file in $portableFiles) {
        $relative = $file.RelativePath.Replace('\', '/')
        $extracted = Join-Path $extractDirectory $file.RelativePath
        if (-not (Test-Path -LiteralPath $extracted -PathType Leaf)) { Stop-Package "portable ZIP is missing entry $relative" }
        if ((Get-Sha256 $extracted) -ne (Get-Sha256 $file.Path)) { Stop-Package "portable ZIP entry digest mismatch: $relative" }
    }
    $extractedFiles = @(Get-ChildItem -LiteralPath $extractDirectory -File -Recurse)
    if ($extractedFiles.Count -ne $portableFiles.Count) { Stop-Package 'portable ZIP contains unexpected or missing file entries' }

    Copy-Item -LiteralPath $msixInput -Destination $finalMsix
    Copy-Item -LiteralPath $zipPath -Destination $finalZip
    $finalMsixIdentity = Read-MsixIdentity $finalMsix
    if ($finalMsixIdentity.Name -cne 'Waypoint.Desktop' -or
        $finalMsixIdentity.Version -cne $msixVersion -or
        $finalMsixIdentity.Publisher -notmatch [regex]::Escape($unsignedPublisherOid) + '$') {
        Stop-Package 'final unsigned MSIX identity does not match the validated Waypoint identity'
    }

    $finalZipEntries = Join-Path $tempDirectory 'final-zip-verified'
    [IO.Directory]::CreateDirectory($finalZipEntries) | Out-Null
    Copy-ZipEntriesSafely $finalZip $finalZipEntries
    $zipFiles = @(Get-ChildItem -LiteralPath $finalZipEntries -File -Recurse)
    if ($zipFiles.Count -ne $portableFiles.Count) { Stop-Package 'final portable ZIP entry count does not match the verified input set' }
    foreach ($file in $portableFiles) {
        $fromFinal = Join-Path $finalZipEntries $file.RelativePath
        if ((Get-Sha256 $fromFinal) -ne (Get-Sha256 $file.Path)) { Stop-Package "final ZIP entry digest mismatch: $($file.RelativePath)" }
    }

    $filesMetadata = @(
        [pscustomobject]@{ path = $finalMsixName; sha256 = Get-Sha256 $finalMsix },
        [pscustomobject]@{ path = $finalZipName; sha256 = Get-Sha256 $finalZip }
    )
    $verificationAssets = @(
        [pscustomobject]@{
            path = $finalMsixName
            method = 'Unsigned test-only MSIX; package identity and SHA-256 were verified; Windows installation requires Add-AppxPackage -AllowUnsigned'
            result = 'not-signed'
        },
        [pscustomobject]@{
            path = $finalZipName
            method = 'Unsigned portable ZIP; archive entry paths and SHA-256 digests were verified; GitHub release provenance is published separately'
            result = 'not-signed'
        }
    )
    $metadata = [ordered]@{
        schema_version = 1
        release_platform = 'windows-x86_64'
        rust_target = $buildTarget
        commit_sha = $commitSha.ToLowerInvariant()
        package_version = $cargoVersion
        signature_status = 'unsigned'
        msix_unsigned_test_install = 'Windows 11 PowerShell: Add-AppxPackage -Path .\Waypoint-windows-x86_64.msix -AllowUnsigned; elevated PowerShell is required for executable content.'
        portable_zip_status = 'Unsigned portable package; run Waypoint.exe from the extracted folder.'
        files = $filesMetadata
        signature_verification = [ordered]@{
            result = 'not-signed'
            method = 'No platform code signature is produced; package identities and archive digests are checked and SHA-256 digests are recorded.'
            assets = $verificationAssets
        }
    }
    $metadataTemporary = Join-Path $outputDirectory '.PACKAGE-METADATA.json.tmp'
    $metadataPath = Join-Path $outputDirectory 'PACKAGE-METADATA.json'
    $json = ConvertTo-Json -InputObject $metadata -Depth 8
    [IO.File]::WriteAllText($metadataTemporary, $json + "`n", [Text.UTF8Encoding]::new($false))
    Move-Item -LiteralPath $metadataTemporary -Destination $metadataPath

    Write-Host "Created and SHA-256-verified unsigned Windows packages in $outputDirectory"
}
finally {
    if (Test-Path -LiteralPath $tempDirectory) {
        Remove-Item -LiteralPath $tempDirectory -Recurse -Force -ErrorAction SilentlyContinue
    }
}
