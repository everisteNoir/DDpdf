<#
Builds the mathematics test PDFs from examples/math-corpus/*.tex into
target/math-corpus. Needs pdflatex (MiKTeX or TeX Live) on the PATH; the
PDFs are not committed.
#>
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Out = Join-Path $Root 'target\math-corpus'
New-Item -ItemType Directory -Force $Out | Out-Null
foreach ($Source in Get-ChildItem (Join-Path $Root 'examples\math-corpus') -Filter *.tex) {
    Write-Host "Building $($Source.Name)..."
    & pdflatex -interaction=nonstopmode -halt-on-error -output-directory $Out $Source.FullName | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "pdflatex failed on $($Source.Name)" }
}
Get-ChildItem $Out -Include *.aux,*.log,*.out -Recurse | Remove-Item -Force
Get-ChildItem $Out -Filter *.pdf | Select-Object Name, Length
