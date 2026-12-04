# Builds the wasm of the web reader and puts it next to the page.
# Usage: pwsh web/build.ps1 [-TargetDir D:\some\target]
param([string]$TargetDir = "$PSScriptRoot\..\target-web")
$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot\proto"
try {
    cargo build --release --target wasm32-unknown-unknown --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
} finally { Pop-Location }
Copy-Item "$TargetDir\wasm32-unknown-unknown\release\ddpdf_web_proto.wasm" "$PSScriptRoot\site\ddpdf.wasm" -Force
Write-Host 'web/site/ddpdf.wasm is ready. Serve web/site with any static server.'
