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

    # DDpdf renders with the pure-Rust Hayro engine; no native PDF library is
    # needed beside the executable. (For an engine comparison build with
    # `--features pdfium`, place a PDFium 7543 pdfium.dll beside the executable.)

    Write-Host "`nDDpdf RELEASE BUILD SUCCESSFUL" -ForegroundColor Green

    Write-Host "Output directory: $OutputDir"
}
finally {
    Pop-Location
}