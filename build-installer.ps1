$ErrorActionPreference = "Stop"

$Root = (Resolve-Path (Join-Path $PSScriptRoot ".")).Path
$IssFile = Join-Path $Root "DDpdf-Setup.iss"

# The version comes from Cargo.toml, so this script never names an old release.
$Manifest = Get-Content (Join-Path $Root "Cargo.toml") -Raw
$VersionMatch = [regex]::Match($Manifest, '(?m)^version\s*=\s*"([^"]+)"')
if (-not $VersionMatch.Success) {
    throw "Could not read the package version from Cargo.toml."
}
$Version = $VersionMatch.Groups[1].Value
$PortableDir = Join-Path $Root "dist\DDpdf-$Version-windows-x64-portable"

if (-not (Test-Path $IssFile -PathType Leaf)) {
    throw "Installer script not found: $IssFile"
}

$RequiredFiles = @(
    "ddpdf.exe",
    "THIRD_PARTY_LICENSES.html",
    "THIRD_PARTY_NOTICES.md"
)

foreach ($File in $RequiredFiles) {
    $Path = Join-Path $PortableDir $File
    if (-not (Test-Path $Path -PathType Leaf)) {
        throw "Portable package is incomplete. Missing: $Path"
    }
}

$Iscc = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
$Compiler = if ($Iscc) { $Iscc.Source } else { $null }

if (-not $Compiler) {
    $Candidates = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
)

    foreach ($Candidate in $Candidates) {
        if ($Candidate -and (Test-Path $Candidate -PathType Leaf)) {
            $Compiler = $Candidate
            break
        }
    }
}

if (-not $Compiler) {
    throw "Inno Setup compiler (ISCC.exe) not found. Install Inno Setup 6.3+ or add ISCC.exe to PATH."
}

Write-Host "Using Inno Setup compiler: $Compiler" -ForegroundColor Cyan
& $Compiler $IssFile

if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup compilation failed with exit code $LASTEXITCODE"
}

$Installer = Join-Path $Root "dist\installer\DDpdf-Setup-$Version-x64.exe"
if (-not (Test-Path $Installer -PathType Leaf)) {
    throw "Installer output was not created: $Installer"
}

$Hash = (Get-FileHash $Installer -Algorithm SHA256).Hash
$HashFile = Join-Path $Root "dist\installer\SHA256SUMS.txt"
"$Hash  $(Split-Path $Installer -Leaf)" |
    Set-Content $HashFile -Encoding ASCII

Write-Host "`nDDpdf installer created successfully." -ForegroundColor Green
Get-Item $Installer | Format-List FullName, Length, LastWriteTime
Write-Host "SHA256: $Hash"
