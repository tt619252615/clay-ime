$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (Test-Path "$PSScriptRoot\.tools\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$PSScriptRoot\.tools\cargo"
    $env:RUSTUP_HOME = "$PSScriptRoot\.tools\rustup"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
cargo test --locked
if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
New-Item -ItemType Directory -Force "$PSScriptRoot\dist" | Out-Null
Copy-Item -LiteralPath "$PSScriptRoot\target\release\clay-ime.exe" -Destination "$PSScriptRoot\dist\Clay.exe"
Copy-Item -LiteralPath "$PSScriptRoot\README.md" -Destination "$PSScriptRoot\dist\README.md"
Write-Host "Ready: $PSScriptRoot\dist\Clay.exe"
