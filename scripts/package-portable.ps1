$ErrorActionPreference = "Stop"

$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

$VersionLine = Select-String `
    -Path (Join-Path $Root "Cargo.toml") `
    -Pattern '^\s*version\s*=\s*"([^"]+)"' |
    Select-Object -First 1

if (-not $VersionLine) {
    throw "Cannot determine DDpdf version from Cargo.toml"
}

$Version = $VersionLine.Matches.Groups[1].Value

$ReleaseDir = Join-Path $Root "target\release"
$DistDir = Join-Path $Root "dist"

$PackageName = "DDpdf-$Version-windows-x64-portable"
$Stage = Join-Path $DistDir $PackageName
$Zip = Join-Path $DistDir "$PackageName.zip"

$RequiredFiles = @(
    "ddpdf.exe"
)

foreach ($File in $RequiredFiles) {
    if (-not (Test-Path (Join-Path $ReleaseDir $File))) {
        throw "Missing required runtime file: $File"
    }
}

New-Item -ItemType Directory -Path $DistDir -Force |
    Out-Null

if (Test-Path $Stage) {
    Remove-Item $Stage -Recurse -Force
}

New-Item -ItemType Directory -Path $Stage -Force |
    Out-Null

# Copy the executable (the Hayro engine needs no native PDF library)
foreach ($File in $RequiredFiles) {
    Copy-Item (Join-Path $ReleaseDir $File) $Stage
}

# Copy documentation and legal notices
$Documents = @(
    "README.md",
    "LICENSE",
    "ACKNOWLEDGEMENTS.md",
    "THIRD_PARTY_NOTICES.md",
    "THIRD_PARTY_LICENSES.html"
)

foreach ($File in $Documents) {
    $Source = Join-Path $Root $File

    if (Test-Path $Source -PathType Leaf) {
        Copy-Item $Source $Stage
    }
}

# Include resource and raw license folders if present
foreach ($Folder in @("assets", "licenses")) {
    $Source = Join-Path $Root $Folder

    if (Test-Path $Source -PathType Container) {
        Copy-Item $Source $Stage -Recurse
    }
}

# Remove previous archive
if (Test-Path $Zip) {
    Remove-Item $Zip -Force
}

# Create portable archive
Compress-Archive `
    -Path $Stage `
    -DestinationPath $Zip `
    -CompressionLevel Optimal

# Generate SHA256
$Hash = (Get-FileHash $Zip -Algorithm SHA256).Hash

"$Hash  $(Split-Path $Zip -Leaf)" |
    Set-Content (Join-Path $DistDir "SHA256SUMS.txt") -Encoding ASCII

Write-Host "`nPORTABLE PACKAGE SUCCESSFUL" -ForegroundColor Green

Write-Host "`nPackage contents:"
Get-ChildItem $Stage -Recurse

Write-Host "`nRelease archive:"
Get-Item $Zip | Format-List FullName, Length

Write-Host "`nSHA256:"
Write-Host $Hash