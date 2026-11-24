param([string]$Version = '0.2.2')
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
$nativeRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot 'dist\native'))
$dest = [IO.Path]::GetFullPath((Join-Path $nativeRoot $Version))
if (Test-Path -LiteralPath $dest) { throw "Versioned packages are immutable: $dest already exists. Use a new -Version." }
Set-Location $PSScriptRoot
New-Item -ItemType Directory -Force "$PSScriptRoot\.tools\tmp" | Out-Null
$env:TEMP = "$PSScriptRoot\.tools\tmp"
$env:TMP = $env:TEMP
if (Test-Path "$PSScriptRoot\.tools\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$PSScriptRoot\.tools\cargo"
    $env:RUSTUP_HOME = "$PSScriptRoot\.tools\rustup"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
$crates = @('translation-client','translation-worker','rime-engine','rime-client','rime-host','native-tip','registrar')
foreach ($crate in $crates) {
    cargo test --manifest-path "$crate\Cargo.toml" --locked
    if ($LASTEXITCODE -ne 0) { throw "$crate tests failed" }
    cargo build --release --manifest-path "$crate\Cargo.toml" --locked
    if ($LASTEXITCODE -ne 0) { throw "$crate release build failed" }
}
$stage = [IO.Path]::GetFullPath((Join-Path $nativeRoot ('.staging-' + $Version + '-' + [Guid]::NewGuid().ToString('N'))))
# Before moving a directory tree, resolve and constrain both absolute paths.
foreach ($path in @($stage,$dest)) {
    if (-not $path.StartsWith($nativeRoot + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Package path escaped native output root' }
}
New-Item -ItemType Directory -Force $stage,"$stage\data","$stage\licenses" | Out-Null
Copy-Item -LiteralPath "$PSScriptRoot\native-tip\target\release\clay_tip.dll" -Destination $stage
Copy-Item -LiteralPath "$PSScriptRoot\translation-worker\target\release\clay-translate.exe" -Destination $stage
Copy-Item -LiteralPath "$PSScriptRoot\registrar\target\release\clay-registrar.exe" -Destination $stage
Copy-Item -LiteralPath "$PSScriptRoot\vendor\rime\dist\lib\rime.dll" -Destination $stage
Copy-Item -LiteralPath "$PSScriptRoot\rime-engine\target\release\clay-rime-setup.exe" -Destination $stage
Copy-Item -LiteralPath "$PSScriptRoot\rime-host\target\release\clay-rime-host.exe" -Destination $stage
Copy-Item -LiteralPath "$PSScriptRoot\rime-client\target\release\clay-rime-control.exe" -Destination $stage
Copy-Item -Path "$PSScriptRoot\vendor\rime-data\*" -Destination "$stage\data" -Recurse -Force
Copy-Item -LiteralPath "$PSScriptRoot\vendor\rime\LICENSE.txt" -Destination "$stage\licenses\librime-LICENSE.txt"
Copy-Item -LiteralPath "$PSScriptRoot\vendor\SOURCES.md" -Destination "$stage\licenses\SOURCES.md"
Copy-Item -LiteralPath "$PSScriptRoot\README.md" -Destination "$stage\README.md"
Set-Content -LiteralPath "$stage\VERSION.txt" -Value $Version -Encoding utf8
$hashes = Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName | ForEach-Object {
    $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $relative = $_.FullName.Substring($stage.Length + 1).Replace('\','/')
    "$hash  $relative"
}
$hashes | Set-Content -LiteralPath "$stage\SHA256SUMS.txt" -Encoding utf8
Move-Item -LiteralPath $stage -Destination $dest
Get-ChildItem -LiteralPath $dest -File | Get-FileHash -Algorithm SHA256 | Format-Table -AutoSize
Write-Host "Native TSF package: $dest"
Write-Host 'No registration was performed. Run the explicit installer only after validation.'
