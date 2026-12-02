[CmdletBinding()]
param(
    [string]$Version,
    [string]$PdfiumBuild = '7543',
    # DDpdf now renders with the pure-Rust Hayro engine and needs no native PDF
    # library. Pass -WithPdfium only to package a build made with
    # `--features pdfium` for engine comparison.
    [switch]$WithPdfium
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $Root

try {
    if ([string]::IsNullOrWhiteSpace($Version)) {
        $manifest = Get-Content (Join-Path $Root 'Cargo.toml') -Raw
        $versionMatch = [regex]::Match($manifest, '(?m)^version\s*=\s*"([^\"]+)"')
        if (-not $versionMatch.Success) {
            throw 'Could not determine version from Cargo.toml.'
        }
        $Version = $versionMatch.Groups[1].Value
    }

    if ($Version -notmatch '^\d+\.\d+\.\d+$') {
        throw "Invalid release version '$Version'. Expected MAJOR.MINOR.PATCH."
    }

    $Exe = Join-Path $Root 'target\x86_64-pc-windows-msvc\release\ddpdf.exe'
    if (-not (Test-Path $Exe -PathType Leaf)) {
        # Also support local builds made with the host target, where Cargo
        # places the executable in target\release.
        $Exe = Join-Path $Root 'target\release\ddpdf.exe'
    }
    if (-not (Test-Path $Exe -PathType Leaf)) {
        throw 'Release executable not found. Build DDpdf before packaging.'
    }

    $LicenseReport = Join-Path $Root 'THIRD_PARTY_LICENSES.html'
    if (-not (Test-Path $LicenseReport -PathType Leaf)) {
        throw 'THIRD_PARTY_LICENSES.html is missing. Run cargo-about before packaging.'
    }

    $Dist = Join-Path $Root 'dist'
    $PackageName = "DDpdf-$Version-windows-x64-portable"
    $Stage = Join-Path $Dist $PackageName
    $PortableZip = Join-Path $Dist "$PackageName.zip"
    $InstallerDir = Join-Path $Dist 'installer'

    New-Item -ItemType Directory -Path $Dist -Force | Out-Null
    if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
    if (Test-Path $PortableZip) { Remove-Item $PortableZip -Force }
    if (Test-Path $InstallerDir) { Remove-Item $InstallerDir -Recurse -Force }
    New-Item -ItemType Directory -Path $Stage -Force | Out-Null
    New-Item -ItemType Directory -Path $InstallerDir -Force | Out-Null

    if ($WithPdfium) {
        Write-Host "Downloading pinned PDFium API build $PdfiumBuild..." -ForegroundColor Cyan
        $PdfiumUrl = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$PdfiumBuild/pdfium-win-x64.tgz"
        $PdfiumArchive = Join-Path ([System.IO.Path]::GetTempPath()) "ddpdf-pdfium-$PdfiumBuild-win-x64.tgz"
        $PdfiumExtract = Join-Path ([System.IO.Path]::GetTempPath()) "ddpdf-pdfium-$PdfiumBuild-extract"

        if (Test-Path $PdfiumArchive) { Remove-Item $PdfiumArchive -Force }
        if (Test-Path $PdfiumExtract) { Remove-Item $PdfiumExtract -Recurse -Force }
        New-Item -ItemType Directory -Path $PdfiumExtract -Force | Out-Null

        Invoke-WebRequest -Uri $PdfiumUrl -OutFile $PdfiumArchive
        if (-not (Test-Path $PdfiumArchive) -or (Get-Item $PdfiumArchive).Length -lt 1MB) {
            throw 'PDFium archive download failed or the archive is unexpectedly small.'
        }

        & tar.exe -xzf $PdfiumArchive -C $PdfiumExtract
        if ($LASTEXITCODE -ne 0) {
            throw "Could not extract PDFium archive (tar exit code $LASTEXITCODE)."
        }

        $VersionFile = Get-ChildItem $PdfiumExtract -Filter 'VERSION' -File -Recurse | Select-Object -First 1
        if (-not $VersionFile) {
            throw 'PDFium archive did not contain its VERSION metadata.'
        }
        $PdfiumVersionText = Get-Content $VersionFile.FullName -Raw
        if ($PdfiumVersionText -notmatch "(?m)(?:^|\s)BUILD=$PdfiumBuild(?:\s|$)") {
            throw "PDFium archive does not identify BUILD=$PdfiumBuild. Refusing to package an incompatible runtime."
        }

        $PdfiumDll = Get-ChildItem $PdfiumExtract -Filter 'pdfium.dll' -File -Recurse |
            Where-Object { $_.FullName -match '[\\/]bin[\\/]pdfium\.dll$' } |
            Select-Object -First 1
        if (-not $PdfiumDll) {
            throw 'The pinned PDFium archive did not contain bin/pdfium.dll.'
        }
    }

    Copy-Item $Exe (Join-Path $Stage 'ddpdf.exe')
    if ($WithPdfium) {
        Copy-Item $PdfiumDll.FullName (Join-Path $Stage 'pdfium.dll')
    }

    # Application documentation and license inventory.
    $RootFiles = @(
        'README.md',
        'LICENSE',
        'ACKNOWLEDGEMENTS.md',
        'THIRD_PARTY_NOTICES.md',
        'THIRD_PARTY_LICENSES.html'
    )
    foreach ($name in $RootFiles) {
        $source = Join-Path $Root $name
        if (Test-Path $source -PathType Leaf) {
            Copy-Item $source $Stage
        }
    }

    $LicenseDir = Join-Path $Stage 'licenses'
    New-Item -ItemType Directory -Path $LicenseDir -Force | Out-Null
    $ProjectLicenses = Join-Path $Root 'licenses'
    if (Test-Path $ProjectLicenses -PathType Container) {
        Copy-Item (Join-Path $ProjectLicenses '*') $LicenseDir -Recurse -Force
    }

    if ($WithPdfium) {
        $PdfiumLicenseDir = Join-Path $LicenseDir 'pdfium'
        New-Item -ItemType Directory -Path $PdfiumLicenseDir -Force | Out-Null

        # Keep the PDFium engine's BSD license and the binary distributor's
        # repository license with the separately downloaded runtime.
        Invoke-WebRequest `
            -Uri 'https://raw.githubusercontent.com/chromium/pdfium/main/LICENSE' `
            -OutFile (Join-Path $PdfiumLicenseDir 'PDFium-LICENSE.txt')
        Invoke-WebRequest `
            -Uri 'https://raw.githubusercontent.com/bblanchon/pdfium-binaries/master/LICENSE' `
            -OutFile (Join-Path $PdfiumLicenseDir 'PDFium-Binaries-LICENSE.txt')

        # Preserve any additional license/notice files included in the upstream archive.
        $UpstreamLegalFiles = Get-ChildItem $PdfiumExtract -File -Recurse |
            Where-Object { $_.Name -match '^(LICENSE|NOTICE|COPYING)(\.|$)|^LICENSES\.chromium\.html$' }
        if ($UpstreamLegalFiles) {
            $UpstreamLegalDir = Join-Path $PdfiumLicenseDir 'upstream'
            New-Item -ItemType Directory -Path $UpstreamLegalDir -Force | Out-Null
            foreach ($legalFile in $UpstreamLegalFiles) {
                Copy-Item $legalFile.FullName (Join-Path $UpstreamLegalDir $legalFile.Name) -Force
            }
        }

        $ArchiveHash = (Get-FileHash $PdfiumArchive -Algorithm SHA256).Hash
        $DllHash = (Get-FileHash (Join-Path $Stage 'pdfium.dll') -Algorithm SHA256).Hash
        $PdfiumInfo = @"
    PDFium runtime bundled with DDpdf $Version

    Engine API build: $PdfiumBuild
    Upstream binary release: bblanchon/pdfium-binaries, tag chromium/$PdfiumBuild
    Download URL: $PdfiumUrl
    Archive SHA-256: $ArchiveHash
    pdfium.dll SHA-256: $DllHash

    The PDFium DLL is a third-party prebuilt binary. Its engine license and the
    binary distributor's license are included in this directory. Additional
    upstream license files found in the archive are preserved under licenses/pdfium/upstream.
    "@
        $PdfiumInfo | Set-Content (Join-Path $PdfiumLicenseDir 'PDFIUM-RUNTIME.txt') -Encoding utf8

        # Add a distribution-specific note without changing the repository copy.
        $NoticesPath = Join-Path $Stage 'THIRD_PARTY_NOTICES.md'
        if (Test-Path $NoticesPath) {
            @"

    ## PDFium runtime in this Windows package

    This Windows package includes the prebuilt 64-bit PDFium runtime for API build $PdfiumBuild,
    obtained from the immutable `chromium/$PdfiumBuild` release of
    [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F$PdfiumBuild).
    The PDFium engine license and binary distributor license are included under
    `licenses/pdfium/`. Any additional license or notice files present in the upstream
    runtime archive are preserved under `licenses/pdfium/upstream/`.

    See `licenses/pdfium/PDFIUM-RUNTIME.txt` for the exact source URL and SHA-256 values.
    "@ | Add-Content -Path $NoticesPath -Encoding utf8
        }
    }

    Write-Host 'Creating Portable ZIP...' -ForegroundColor Cyan
    Compress-Archive -Path (Join-Path $Stage '*') -DestinationPath $PortableZip -CompressionLevel Optimal

    # Find Inno Setup compiler, supporting per-user and machine-wide installs.
    $IsccCandidates = @(
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe'),
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
    )
    $ISCC = $IsccCandidates | Where-Object { $_ -and (Test-Path $_ -PathType Leaf) } | Select-Object -First 1
    if (-not $ISCC) {
        $ISCCCommand = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
        if ($ISCCCommand) { $ISCC = $ISCCCommand.Source }
    }
    if (-not $ISCC) {
        throw 'ISCC.exe not found. Install Inno Setup 6.3+ (or 7.x) before packaging the installer.'
    }

    $IssFile = Join-Path $Root 'DDpdf-Setup.iss'
    if (-not (Test-Path $IssFile -PathType Leaf)) {
        throw 'DDpdf-Setup.iss is missing from the repository root.'
    }

    # Validate the exact staging directory before invoking Inno Setup. This
    # prevents a stale/default PackageDir in the .iss file from producing an
    # opaque "No files found" error in the compiler.
    if (-not (Test-Path $Stage -PathType Container)) {
        throw "Portable staging directory does not exist: $Stage"
    }
    $RequiredStaged = if ($WithPdfium) { @('ddpdf.exe', 'pdfium.dll') } else { @('ddpdf.exe') }
    foreach ($required in $RequiredStaged) {
        $requiredPath = Join-Path $Stage $required
        if (-not (Test-Path $requiredPath -PathType Leaf)) {
            throw "Portable staging directory is missing required file: $requiredPath"
        }
    }
    $StagedFileCount = @(Get-ChildItem $Stage -File -Recurse).Count
    if ($StagedFileCount -lt $RequiredStaged.Count) {
        throw "Portable staging directory contains too few files ($StagedFileCount): $Stage"
    }
    Write-Host "Installer source directory: $Stage ($StagedFileCount files)" -ForegroundColor DarkCyan

    # Create a temporary .iss next to the original script, replacing the
    # version and PackageDir defaults with exact values. This avoids relying
    # on command-line preprocessor defines and prevents a stale 0.3.2 path
    # from being used when building a later version such as 0.3.3.
    $GeneratedIss = Join-Path $Root '.DDpdf-Setup.generated.iss'
    $IssContent = Get-Content -LiteralPath $IssFile -Raw
    $AppVersionPattern = '(?m)^\s*#define\s+AppVersion\s+"[^"]*"\s*$'
    $PackageDirPattern = '(?m)^\s*#define\s+PackageDir\s+.*$'
    if (-not [regex]::IsMatch($IssContent, $AppVersionPattern)) {
        throw 'DDpdf-Setup.iss does not contain the expected AppVersion #define.'
    }
    if (-not [regex]::IsMatch($IssContent, $PackageDirPattern)) {
        throw 'DDpdf-Setup.iss does not contain the expected PackageDir #define.'
    }
    $IssContent = [regex]::Replace($IssContent, $AppVersionPattern, ('#define AppVersion "' + $Version + '"'))
    $IssContent = [regex]::Replace($IssContent, $PackageDirPattern, ('#define PackageDir "' + $Stage + '"'))
    Set-Content -LiteralPath $GeneratedIss -Value $IssContent -Encoding UTF8

    $InstallerBaseName = "DDpdf-Setup-$Version-x64"
    Write-Host "Compiling installer with $ISCC ..." -ForegroundColor Cyan
    Write-Host "Inno Setup PackageDir: $Stage" -ForegroundColor DarkCyan
    & $ISCC "/O$InstallerDir" "/F$InstallerBaseName" $GeneratedIss
    $ISCCExitCode = $LASTEXITCODE
    if ($ISCCExitCode -ne 0) {
        throw "Inno Setup compilation failed with exit code $ISCCExitCode."
    }

    $Installer = Join-Path $InstallerDir "$InstallerBaseName.exe"
    if (-not (Test-Path $Installer -PathType Leaf)) {
        throw "Installer output was not created: $Installer"
    }

    $PortableHash = (Get-FileHash $PortableZip -Algorithm SHA256).Hash
    $InstallerHash = (Get-FileHash $Installer -Algorithm SHA256).Hash
    $ChecksumLines = @(
        "$PortableHash  $(Split-Path $PortableZip -Leaf)",
        "$InstallerHash  $(Split-Path $Installer -Leaf)"
    )
    $ChecksumLines | Set-Content (Join-Path $Dist 'SHA256SUMS.txt') -Encoding ascii

    Write-Host "`nDDpdf $Version release packages created successfully." -ForegroundColor Green
    Get-Item $PortableZip, $Installer | Format-Table FullName, Length
    Write-Host "Checksums: $(Join-Path $Dist 'SHA256SUMS.txt')"
}
finally {
    $GeneratedIssPath = Join-Path $Root '.DDpdf-Setup.generated.iss'
    if (Test-Path $GeneratedIssPath -PathType Leaf) {
        Remove-Item $GeneratedIssPath -Force
    }
    Pop-Location
}
