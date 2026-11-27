$ErrorActionPreference = "Stop"

Write-Host "== DDpdf: formatting check ==" -ForegroundColor Cyan
cargo fmt --all
cargo fmt --all -- --check

Write-Host "== DDpdf: compile check ==" -ForegroundColor Cyan
cargo check
cargo test

Write-Host "== DDpdf: release build ==" -ForegroundColor Cyan
cargo build --release

$exe = Join-Path $PSScriptRoot "..\target\release\ddpdf.exe"
$pdfiumCandidates = @()
if ($env:PDFIUM_DLL) { $pdfiumCandidates += $env:PDFIUM_DLL }
$pdfiumCandidates += (Join-Path $PSScriptRoot "..\pdfium.dll")
$pdfiumCandidates += (Join-Path (Split-Path $exe) "pdfium.dll")

foreach ($candidate in $pdfiumCandidates) {
    if (Test-Path $candidate -PathType Leaf) {
        $destination = Join-Path (Split-Path $exe) "pdfium.dll"
        if ((Resolve-Path $candidate).Path -ne $destination) {
            Copy-Item $candidate $destination -Force
        }
        Write-Host "Copied PDFium runtime to $destination" -ForegroundColor Green
        break
    }
}

Write-Host "Build complete: $exe" -ForegroundColor Green
Write-Host "Runtime note: place a compatible 64-bit PDFium 7543 pdfium.dll beside the executable." -ForegroundColor Yellow
