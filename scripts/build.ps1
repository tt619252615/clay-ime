param([string]$Version = '0.2.2', [string]$CompatibleBrokerVersion)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
$nativeRoot = [IO.Path]::GetFullPath((Join-Path $repo 'dist\native'))
$dest = [IO.Path]::GetFullPath((Join-Path $nativeRoot $Version))
if (Test-Path -LiteralPath $dest) { throw "Versioned packages are immutable: $dest already exists. Use a new -Version." }
Set-Location $repo
if ($CompatibleBrokerVersion) {
    if ($CompatibleBrokerVersion -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$' -or $CompatibleBrokerVersion -eq $Version) { throw 'Expected a different compatible sibling package version' }
    & "$PSScriptRoot\verify.ps1" -Version $CompatibleBrokerVersion
    if (-not (Test-Path -LiteralPath "$nativeRoot\$CompatibleBrokerVersion\clay-rime-host.exe" -PathType Leaf)) { throw 'Compatible broker executable missing' }
}
New-Item -ItemType Directory -Force "$repo\.tools\tmp" | Out-Null
$env:TEMP = "$repo\.tools\tmp"
$env:TMP = $env:TEMP
if (Test-Path "$repo\.tools\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$repo\.tools\cargo"
    $env:RUSTUP_HOME = "$repo\.tools\rustup"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
$oldBrokerVersion = $env:CLAY_COMPATIBLE_BROKER_VERSION
try {
    $env:CLAY_COMPATIBLE_BROKER_VERSION = if ($CompatibleBrokerVersion) { $CompatibleBrokerVersion } else { $null }
    $crates = @('translation-client','translation-worker','rime-engine','rime-client','rime-host','native-tip','tip-loader','desktop-mascot','registrar')
    foreach ($crate in $crates) {
        cargo test --manifest-path "crates\$crate\Cargo.toml" --locked
        if ($LASTEXITCODE -ne 0) { throw "$crate tests failed" }
        cargo build --release --manifest-path "crates\$crate\Cargo.toml" --locked
        if ($LASTEXITCODE -ne 0) { throw "$crate release build failed" }
    }
} finally {
    $env:CLAY_COMPATIBLE_BROKER_VERSION = $oldBrokerVersion
}
$stage = [IO.Path]::GetFullPath((Join-Path $nativeRoot ('.staging-' + $Version + '-' + [Guid]::NewGuid().ToString('N'))))
# Before moving a directory tree, resolve and constrain both absolute paths.
foreach ($path in @($stage,$dest)) {
    if (-not $path.StartsWith($nativeRoot + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Package path escaped native output root' }
}
New-Item -ItemType Directory -Force $stage,"$stage\data","$stage\licenses" | Out-Null
Copy-Item -LiteralPath "$repo\crates\native-tip\target\release\clay_tip.dll" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\tip-loader\target\release\clay_tip_loader.dll" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\desktop-mascot\target\release\clay-mascot.exe" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\translation-worker\target\release\clay-translate.exe" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\registrar\target\release\clay-registrar.exe" -Destination $stage
Copy-Item -LiteralPath "$repo\vendor\rime\dist\lib\rime.dll" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\rime-engine\target\release\clay-rime-setup.exe" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\rime-host\target\release\clay-rime-host.exe" -Destination $stage
Copy-Item -LiteralPath "$repo\crates\rime-client\target\release\clay-rime-control.exe" -Destination $stage
Copy-Item -Path "$repo\vendor\rime-data\*" -Destination "$stage\data" -Recurse -Force
Copy-Item -LiteralPath "$repo\vendor\rime\LICENSE.txt" -Destination "$stage\licenses\librime-LICENSE.txt"
Copy-Item -LiteralPath "$repo\vendor\SOURCES.md" -Destination "$stage\licenses\SOURCES.md"
# The repository README is only a homepage now: the package ships the usage
# guide as its README (keys, settings, desktop Taotao) and the install, upgrade
# and uninstall steps as DEVELOPMENT.md.
Copy-Item -LiteralPath "$repo\docs\GUIDE.md" -Destination "$stage\README.md"
Copy-Item -LiteralPath "$repo\docs\DEVELOPMENT.md" -Destination "$stage\DEVELOPMENT.md"
Set-Content -LiteralPath "$stage\VERSION.txt" -Value $Version -Encoding utf8
if ($CompatibleBrokerVersion) {
    Set-Content -LiteralPath "$stage\BROKER-VERSION.txt" -Value $CompatibleBrokerVersion -Encoding utf8
}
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
