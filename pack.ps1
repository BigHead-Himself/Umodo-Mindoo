# Makes the package of Mindoo that Umodo starts it from: the app umodo-mindoo.exe, and beside it, in the folder mindoo, the
# program that records with all it needs, as install.ps1 lays it out. A Mindoo that is installed on its own stays as it is,
# and is the one that the app talks to as long as it runs.
#
#   pwsh -File pack.ps1 -To <Umodo's main folder> -Pack <umodo-pack.exe, from Umodo-Core> [-Version 0.1.0] [-NoBuild]
param([Parameter(Mandatory)][string]$To, [Parameter(Mandatory)][string]$Pack, [string]$Version = '0.1.0', [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$app = Join-Path $PSScriptRoot 'rust\app'
if (-not $NoBuild) {
    Push-Location $app
    try { cargo build --release --locked; if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" } } finally { Pop-Location }
}
$built = Join-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $app 'target' }) 'release\umodo-mindoo.exe'
$with = Join-Path ([IO.Path]::GetTempPath()) "mindoo-package-$PID"
try {
    & (Join-Path $PSScriptRoot 'install.ps1') -Dest (Join-Path $with 'code\windows-x64\mindoo') -Beside -NoStart -NoBuild:$NoBuild
    & $Pack $built --to $To --with $with --version $Version
    if ($LASTEXITCODE) { throw "umodo-pack failed ($LASTEXITCODE)" }
} finally { Remove-Item $with -Recurse -Force -ErrorAction Ignore }
