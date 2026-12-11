# Archived input-panel experiment (docs/LEGACY-FLOAT.md). Not the product:
# scripts\build.ps1 builds the TSF input method.
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)  # this folder is crates\legacy-panel
Set-Location $PSScriptRoot
if (Test-Path "$repo\.tools\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$repo\.tools\cargo"
    $env:RUSTUP_HOME = "$repo\.tools\rustup"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
cargo test --locked --features legacy-panel
if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
cargo build --release --locked --features legacy-panel
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
New-Item -ItemType Directory -Force "$PSScriptRoot\dist" | Out-Null
Copy-Item -LiteralPath "$PSScriptRoot\target\release\clay-legacy-panel.exe" -Destination "$PSScriptRoot\dist\Clay.exe"
Copy-Item -LiteralPath "$repo\docs\LEGACY-FLOAT.md" -Destination "$PSScriptRoot\dist\README.md"
Write-Host "Ready: $PSScriptRoot\dist\Clay.exe"
