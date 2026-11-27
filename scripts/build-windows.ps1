$ErrorActionPreference = "Stop"

$ProjectRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

Push-Location $ProjectRoot

try {
    function Invoke-Step {
        param(
            [string]$Name,
            [scriptblock]$Command
        )

        Write-Host "`n== $Name ==" -ForegroundColor Cyan

        & $Command

        if ($LASTEXITCODE -ne 0) {
            throw "$Name failed with exit code $LASTEXITCODE"
        }
    }

    # Verify the Windows build environment
    $RustInfo = rustc -vV
    $HostLine = $RustInfo |
        Where-Object { $_ -like "host:*" } |
        Select-Object -First 1

    if (-not $HostLine) {
        throw "Unable to determine Rust host target."
    }

    $HostTarget = ($HostLine -split ":", 2)[1].Trim()

    Write-Host "Rust target: $HostTarget" -ForegroundColor Green

    if ($HostTarget -ne "x86_64-pc-windows-msvc") {
        throw "Expected x86_64-pc-windows-msvc."
    }

    # 1. Format
    Invoke-Step "Formatting check" {
        cargo fmt --all -- --check
    }

    # 2. Clippy
    Invoke-Step "Clippy" {
        cargo clippy --locked --all-targets -- -D warnings
    }

    # 3. Tests
    Invoke-Step "Tests" {
        cargo test --locked --all-targets
    }

    # 4. Release build
    Invoke-Step "Release build" {
        cargo build --release --locked
    }

    # 5. Verify executable
    $OutputDir = Join-Path $ProjectRoot "target\release"
    $Exe = Join-Path $OutputDir "ddpdf.exe"

    if (-not (Test-Path $Exe -PathType Leaf)) {
        throw "Release executable not found: $Exe"
    }

    Write-Host "`nExecutable generated:" -ForegroundColor Green

    Get-Item $Exe |
        Format-List FullName, Length, LastWriteTime

    # 6. Locate PDFium
    $PdfiumCandidates = @()

    if ($env:PDFIUM_DLL) {
        $PdfiumCandidates += $env:PDFIUM_DLL
    }

    $PdfiumCandidates += Join-Path $ProjectRoot "pdfium.dll"
    $PdfiumCandidates += Join-Path $OutputDir "pdfium.dll"

    $PdfiumFound = $null

    foreach ($Candidate in $PdfiumCandidates) {
        if (Test-Path $Candidate -PathType Leaf) {
            $PdfiumFound = (Resolve-Path $Candidate).Path
            break
        }
    }

    # 7. Copy PDFium beside executable
    if ($PdfiumFound) {
        $PdfiumDestination = Join-Path $OutputDir "pdfium.dll"

        if ([System.IO.Path]::GetFullPath($PdfiumFound) -ne
            [System.IO.Path]::GetFullPath($PdfiumDestination)) {

            Copy-Item $PdfiumFound $PdfiumDestination -Force
        }

        Write-Host "PDFium runtime found and prepared." -ForegroundColor Green
    }
    else {
        Write-Warning @"
PDFium DLL was not found.

The executable was built successfully, but it cannot be
used until a compatible 64-bit PDFium 7543 DLL is supplied.

Set the PDFIUM_DLL environment variable or place pdfium.dll
in the project root and run this script again.
"@
    }

    Write-Host "`nDDpdf RELEASE BUILD SUCCESSFUL" -ForegroundColor Green

    Write-Host "Output directory: $OutputDir"
}
finally {
    Pop-Location
}