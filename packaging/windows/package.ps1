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

function Get-SignToolPath {
    $programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
    if ([string]::IsNullOrWhiteSpace($programFilesX86)) {
        Stop-Package 'ProgramFiles(x86) is not defined on the Windows runner'
    }
    $kitsRoot = Join-Path $programFilesX86 'Windows Kits\10\bin'
    if (-not (Test-Path -LiteralPath $kitsRoot -PathType Container)) {
        Stop-Package "Windows SDK SignTool directory is missing: $kitsRoot"
    }

    $candidates = @(
        Get-ChildItem -LiteralPath $kitsRoot -Directory -ErrorAction Stop |
            Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
            ForEach-Object {
                $version = [version]$_.Name
                $path = Join-Path $_.FullName 'x64\signtool.exe'
                if ($version -ge [version]'10.0.26100.0' -and (Test-Path -LiteralPath $path -PathType Leaf)) {
                    [pscustomobject]@{ Version = $version; Path = $path }
                }
            } |
            Sort-Object Version -Descending
    )
    if ($candidates.Count -eq 0) {
        Stop-Package 'Windows SDK 10.0.26100.0 or later SignTool.exe (x64) is required'
    }
    return $candidates[0].Path
}

function Invoke-SignTool([string[]]$Arguments, [string]$Action) {
    $output = @(& $script:signtool @Arguments 2>&1)
    $exitCode = $LASTEXITCODE
    $transcript = ($output | ForEach-Object { [string]$_ }) -join "`n"
    if ($exitCode -ne 0) {
        Stop-Package "SignTool $Action failed with exit code $exitCode.`n$transcript"
    }
    return $transcript
}

function Assert-AuthenticodeSignature([string]$Path, [string]$Label, [switch]$RequireWaypointSigner) {
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne [Management.Automation.SignatureStatus]::Valid) {
        Stop-Package "$Label does not have a valid Authenticode/package signature (status: $($signature.Status); $($signature.StatusMessage))"
    }
    if ($null -eq $signature.SignerCertificate) {
        Stop-Package "$Label has no signer certificate"
    }
    if ($RequireWaypointSigner) {
        if ($signature.SignerCertificate.Thumbprint -ne $script:expectedThumbprint) {
            Stop-Package "$Label was signed by an unexpected certificate thumbprint"
        }
        if ($signature.SignerCertificate.Subject -cne $script:expectedPublisher) {
            Stop-Package "$Label signer subject does not exactly match WAYPOINT_WINDOWS_PUBLISHER"
        }
    }
}

function Assert-SignToolVerification([string]$Path, [string]$Label) {
    $transcript = Invoke-SignTool @('verify', '/pa', '/all', '/tw', '/v', $Path) "verification of $Label"
    # /tw makes a missing timestamp a SignTool warning. Invoke-SignTool treats every
    # non-zero exit status, including warnings, as a hard failure. Do not parse localized text.
    return $transcript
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
                Stop-Package 'unsigned MSIX must contain exactly one root AppxManifest.xml'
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

function Get-PeMachine([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $reader = [IO.BinaryReader]::new($stream)
        if ($stream.Length -lt 64) { return $null }
        $stream.Position = 0x3c
        $peOffset = $reader.ReadInt32()
        if ($peOffset -lt 64 -or $peOffset + 6 -gt $stream.Length) { return $null }
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550) { return $null }
        return $reader.ReadUInt16()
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
$pfxBase64 = Get-RequiredEnvironment 'WAYPOINT_WINDOWS_SIGNING_PFX_BASE64'
$pfxPassword = Get-RequiredEnvironment 'WAYPOINT_WINDOWS_SIGNING_PFX_PASSWORD'
$expectedPublisher = Get-RequiredEnvironment 'WAYPOINT_WINDOWS_PUBLISHER'
$expectedThumbprint = (Get-RequiredEnvironment 'WAYPOINT_WINDOWS_PUBLISHER_THUMBPRINT').Replace(' ', '').ToUpperInvariant()
$timestampUrl = [Environment]::GetEnvironmentVariable('WAYPOINT_WINDOWS_TIMESTAMP_URL')
if ([string]::IsNullOrWhiteSpace($timestampUrl)) {
    $timestampUrl = 'https://timestamp.acs.microsoft.com'
}

if ($releasePlatform -cne 'windows-x86_64') { Stop-Package 'WAYPOINT_RELEASE_PLATFORM must be windows-x86_64' }
if ($buildTarget -cne 'x86_64-pc-windows-msvc') { Stop-Package 'WAYPOINT_BUILD_TARGET must be x86_64-pc-windows-msvc' }
if ($commitSha -notmatch '^[0-9a-fA-F]{40}$') { Stop-Package 'WAYPOINT_COMMIT_SHA must be a full 40-character commit SHA' }
if ($expectedThumbprint -notmatch '^[0-9A-F]{40}$') { Stop-Package 'WAYPOINT_WINDOWS_PUBLISHER_THUMBPRINT must be a 40-digit SHA-1 certificate thumbprint' }
if ($expectedPublisher -notmatch '^CN=.+') { Stop-Package 'WAYPOINT_WINDOWS_PUBLISHER must be an exact distinguished-name publisher string beginning with CN=' }
if (-not [Uri]::IsWellFormedUriString($timestampUrl, [UriKind]::Absolute) -or ([Uri]$timestampUrl).Scheme -cne 'https') {
    Stop-Package 'WAYPOINT_WINDOWS_TIMESTAMP_URL must be an HTTPS RFC 3161 timestamp service URL'
}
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
    if ((Get-PeMachine $requiredFile) -ne 0x8664) { Stop-Package "release output is not an x64 PE image: $requiredFile" }
}

$cargoVersion = Get-WorkspaceVersion (Join-Path $repoRoot 'Cargo.toml')
$msixVersion = "$cargoVersion.0"
$msixIdentity = Read-MsixIdentity $msixInput
if ($msixIdentity.Publisher -cne $expectedPublisher) {
    Stop-Package "MSIX publisher '$($msixIdentity.Publisher)' does not match WAYPOINT_WINDOWS_PUBLISHER; release MSBuild must use the production publisher identity"
}
if ($msixIdentity.Version -cne $msixVersion) {
    Stop-Package "MSIX version '$($msixIdentity.Version)' does not match workspace package version '$msixVersion'"
}
if ([string]::IsNullOrWhiteSpace($msixIdentity.Name)) { Stop-Package 'MSIX identity name is empty' }
if ($msixIdentity.Name -cne 'Waypoint.Desktop') { Stop-Package "unexpected MSIX identity name: $($msixIdentity.Name)" }

try {
    $pfxBytes = [Convert]::FromBase64String($pfxBase64)
}
catch {
    Stop-Package 'WAYPOINT_WINDOWS_SIGNING_PFX_BASE64 is not valid base64'
}
if ($pfxBytes.Length -lt 1024 -or $pfxBytes.Length -gt 10MB) { Stop-Package 'decoded signing PFX size is outside the supported bounds' }

$script:signtool = Get-SignToolPath
$script:expectedPublisher = $expectedPublisher
$script:expectedThumbprint = $expectedThumbprint
$timestampUrl = $timestampUrl.TrimEnd('/')

if (-not (Test-Path -LiteralPath $outputDirectory -PathType Container)) {
    [IO.Directory]::CreateDirectory($outputDirectory) | Out-Null
}
if (Get-ChildItem -LiteralPath $outputDirectory -Force | Select-Object -First 1) {
    Stop-Package "package output directory must be empty to prevent stale artifacts: $outputDirectory"
}

$runTemp = [Environment]::GetEnvironmentVariable('RUNNER_TEMP')
if ([string]::IsNullOrWhiteSpace($runTemp)) { $runTemp = [IO.Path]::GetTempPath() }
$tempDirectory = Join-Path $runTemp ("waypoint-windows-package-" + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($tempDirectory) | Out-Null
$pfxPath = Join-Path $tempDirectory 'signing.pfx'
$zipRoot = Join-Path $tempDirectory 'portable'
$zipPath = Join-Path $tempDirectory 'Waypoint-windows-x86_64.zip'
$signedMsixPath = Join-Path $tempDirectory 'Waypoint-windows-x86_64.msix'
$extractDirectory = Join-Path $tempDirectory 'zip-verified'
$importedCertificate = $null
$importedCertificates = @()

try {
    [IO.File]::WriteAllBytes($pfxPath, $pfxBytes)
    [Array]::Clear($pfxBytes, 0, $pfxBytes.Length)
    $pfxBase64 = $null
    [Environment]::SetEnvironmentVariable('WAYPOINT_WINDOWS_SIGNING_PFX_BASE64', $null, [EnvironmentVariableTarget]::Process)
    $securePassword = ConvertTo-SecureString -String $pfxPassword -AsPlainText -Force
    $pfxPassword = $null
    [Environment]::SetEnvironmentVariable('WAYPOINT_WINDOWS_SIGNING_PFX_PASSWORD', $null, [EnvironmentVariableTarget]::Process)
    if (Test-Path -LiteralPath "Cert:\CurrentUser\My\$expectedThumbprint") {
        Stop-Package 'release signing certificate already exists in the runner certificate store; use a clean hosted runner'
    }
    $importedCertificates = @(Import-PfxCertificate -FilePath $pfxPath -CertStoreLocation 'Cert:\CurrentUser\My' -Password $securePassword -ErrorAction Stop)
    $matches = @($importedCertificates | Where-Object { $_.Thumbprint -eq $expectedThumbprint -and $_.HasPrivateKey })
    if ($matches.Count -ne 1) { Stop-Package 'PFX must contain exactly one certificate matching WAYPOINT_WINDOWS_PUBLISHER_THUMBPRINT with its private key' }
    $importedCertificate = $matches[0]
    if ($importedCertificate.Subject -cne $expectedPublisher) {
        Stop-Package 'signing certificate subject does not exactly match WAYPOINT_WINDOWS_PUBLISHER'
    }
    $now = Get-Date
    if ($importedCertificate.NotBefore.ToUniversalTime() -gt $now.ToUniversalTime() -or
        $importedCertificate.NotAfter.ToUniversalTime() -lt $now.ToUniversalTime()) {
        Stop-Package 'production code-signing certificate is not currently valid'
    }
    $codeSigningEku = $false
    foreach ($extension in $importedCertificate.Extensions) {
        if ($extension -is [Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]) {
            foreach ($oid in $extension.EnhancedKeyUsages) {
                if ($oid.Value -eq '1.3.6.1.5.5.7.3.3') { $codeSigningEku = $true }
            }
        }
    }
    if (-not $codeSigningEku) { Stop-Package 'signing certificate does not include the Code Signing extended key usage' }

    $chain = [Security.Cryptography.X509Certificates.X509Chain]::new()
    try {
        $chain.ChainPolicy.RevocationMode = [Security.Cryptography.X509Certificates.X509RevocationMode]::Online
        $chain.ChainPolicy.RevocationFlag = [Security.Cryptography.X509Certificates.X509RevocationFlag]::EntireChain
        if (-not $chain.Build($importedCertificate)) {
            $chainErrors = ($chain.ChainStatus | ForEach-Object { $_.StatusInformation.Trim() }) -join '; '
            Stop-Package "production code-signing certificate does not build a trusted, revocation-checked chain: $chainErrors"
        }
    }
    finally {
        $chain.Dispose()
    }

    $unsignedStatus = Get-AuthenticodeSignature -LiteralPath $msixInput
    if ($unsignedStatus.Status -ne [Management.Automation.SignatureStatus]::NotSigned) {
        Stop-Package "MSBuild input MSIX must be unsigned before release signing (status: $($unsignedStatus.Status))"
    }

    # The portable output must contain the same application and all app-local runtime resources
    # emitted by the hosted MSBuild release build. Debug symbols and package intermediates are not
    # distributed. Waypoint's executable and Rust DLL are signed below; vendor binaries keep
    # their original publisher signatures and are verified without re-signing.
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
        if ((Get-PeMachine $file.Path) -ne 0x8664) { Stop-Package "portable runtime includes a non-x64 PE image: $($file.RelativePath)" }
        $isWaypointBinary = $file.RelativePath -ceq 'Waypoint.exe' -or $file.RelativePath -ceq 'waypoint_desktop_ffi.dll'
        if ($isWaypointBinary) {
            $null = Invoke-SignTool @(
                'sign', '/sha1', $expectedThumbprint, '/fd', 'SHA256', '/tr', $timestampUrl, '/td', 'SHA256', '/v', $file.Path
            ) "signing $($file.RelativePath)"
        }
        $null = Assert-SignToolVerification $file.Path $file.RelativePath
        $null = Assert-AuthenticodeSignature $file.Path $file.RelativePath -RequireWaypointSigner:$isWaypointBinary
    }

    $signedMsixInput = $msixInput
    Copy-Item -LiteralPath $signedMsixInput -Destination $signedMsixPath
    $null = Invoke-SignTool @(
        'sign', '/sha1', $expectedThumbprint, '/fd', 'SHA256', '/tr', $timestampUrl, '/td', 'SHA256', '/v', $signedMsixPath
    ) 'signing the MSIX package'
    $null = Assert-AuthenticodeSignature $signedMsixPath 'MSIX package' -RequireWaypointSigner
    $msixVerification = Assert-SignToolVerification $signedMsixPath 'MSIX package'
    if ([string]::IsNullOrWhiteSpace($msixVerification)) { Stop-Package 'SignTool produced no successful MSIX verification output' }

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
        if ([IO.Path]::GetExtension($extracted) -in @('.exe', '.dll')) {
            $null = Assert-SignToolVerification $extracted "ZIP entry $relative"
            $owned = $relative -ceq 'Waypoint.exe' -or $relative -ceq 'waypoint_desktop_ffi.dll'
            $null = Assert-AuthenticodeSignature $extracted "ZIP entry $relative" -RequireWaypointSigner:$owned
        }
    }
    $extractedFiles = @(Get-ChildItem -LiteralPath $extractDirectory -File -Recurse)
    if ($extractedFiles.Count -ne $portableFiles.Count) { Stop-Package 'portable ZIP contains unexpected or missing file entries' }

    $finalMsixName = 'Waypoint-windows-x86_64.msix'
    $finalZipName = 'Waypoint-windows-x86_64.zip'
    $finalMsix = Join-Path $outputDirectory $finalMsixName
    $finalZip = Join-Path $outputDirectory $finalZipName
    Copy-Item -LiteralPath $signedMsixPath -Destination $finalMsix
    Copy-Item -LiteralPath $zipPath -Destination $finalZip

    $finalMsixIdentity = Read-MsixIdentity $finalMsix
    if ($finalMsixIdentity.Publisher -cne $expectedPublisher -or $finalMsixIdentity.Version -cne $msixVersion) {
        Stop-Package 'signed MSIX identity changed unexpectedly after packaging'
    }
    $null = Assert-SignToolVerification $finalMsix 'final MSIX package'
    $null = Assert-AuthenticodeSignature $finalMsix 'final MSIX package' -RequireWaypointSigner
    # SignTool cannot Authenticode-sign a ZIP as a container. The ZIP is verified by its entry
    # hashes and individually trusted/timestamped PE signatures; the workflow later attests the
    # final ZIP bytes as a GitHub artifact.
    $finalZipEntries = Join-Path $tempDirectory 'final-zip-verified'
    [IO.Directory]::CreateDirectory($finalZipEntries) | Out-Null
    Copy-ZipEntriesSafely $finalZip $finalZipEntries
    $zipFiles = @(Get-ChildItem -LiteralPath $finalZipEntries -File -Recurse)
    if ($zipFiles.Count -ne $portableFiles.Count) { Stop-Package 'final portable ZIP entry count does not match the verified input set' }
    foreach ($file in $portableFiles) {
        $fromFinal = Join-Path $finalZipEntries $file.RelativePath
        if ((Get-Sha256 $fromFinal) -ne (Get-Sha256 $file.Path)) { Stop-Package "final ZIP entry digest mismatch: $($file.RelativePath)" }
        if ([IO.Path]::GetExtension($fromFinal) -in @('.exe', '.dll')) {
            $null = Assert-SignToolVerification $fromFinal "final ZIP entry $($file.RelativePath)"
            $owned = $file.RelativePath -ceq 'Waypoint.exe' -or $file.RelativePath -ceq 'waypoint_desktop_ffi.dll'
            $null = Assert-AuthenticodeSignature $fromFinal "final ZIP entry $($file.RelativePath)" -RequireWaypointSigner:$owned
        }
    }

    $filesMetadata = @(
        [pscustomobject]@{ path = $finalMsixName; sha256 = Get-Sha256 $finalMsix },
        [pscustomobject]@{ path = $finalZipName; sha256 = Get-Sha256 $finalZip }
    )
    $verificationAssets = @(
        [pscustomobject]@{
            path = $finalMsixName
            method = 'SignTool /pa /tw verified the MSIX package signature, trusted publisher certificate, and RFC 3161 timestamp'
            result = 'verified'
        },
        [pscustomobject]@{
            path = $finalZipName
            method = 'ZIP entry hashes verified; every packaged PE image has a trusted SHA-256 Authenticode signature and RFC 3161 timestamp; the GitHub release workflow adds build provenance to the published asset'
            result = 'verified'
        }
    )
    $metadata = [ordered]@{
        schema_version = 1
        release_platform = 'windows-x86_64'
        rust_target = $buildTarget
        commit_sha = $commitSha.ToLowerInvariant()
        package_version = $cargoVersion
        signature_status = 'signed'
        signing_publisher = $expectedPublisher
        signing_certificate_thumbprint = $expectedThumbprint
        signing_digest = 'SHA256'
        timestamp_protocol = 'RFC3161'
        timestamp_authority = $timestampUrl
        portable_zip_container_signature = 'No embedded container signature; contained PE signatures and entry digests are verified; the GitHub release workflow publishes a build provenance attestation alongside the release asset.'
        files = $filesMetadata
        signature_verification = [ordered]@{
            result = 'verified'
            assets = $verificationAssets
        }
    }
    $metadataTemporary = Join-Path $outputDirectory '.PACKAGE-METADATA.json.tmp'
    $metadataPath = Join-Path $outputDirectory 'PACKAGE-METADATA.json'
    $json = ConvertTo-Json -InputObject $metadata -Depth 8
    [IO.File]::WriteAllText($metadataTemporary, $json + "`n", [Text.UTF8Encoding]::new($false))
    Move-Item -LiteralPath $metadataTemporary -Destination $metadataPath

    Write-Host "Created and verified Windows release packages in $outputDirectory"
}
finally {
    foreach ($certificate in $importedCertificates) {
        $certificatePath = "Cert:\CurrentUser\My\$($certificate.Thumbprint)"
        if (Test-Path -LiteralPath $certificatePath) {
            Remove-Item -LiteralPath $certificatePath -Force -ErrorAction SilentlyContinue
        }
    }
    if (Test-Path -LiteralPath $tempDirectory) {
        Remove-Item -LiteralPath $tempDirectory -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $pfxPath) {
        Remove-Item -LiteralPath $pfxPath -Force -ErrorAction SilentlyContinue
    }
    $securePassword = $null
    $pfxPassword = $null
    $pfxBase64 = $null
}
