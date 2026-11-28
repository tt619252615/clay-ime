param([string]$Version = '0.2.2', [switch]$Probe)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
$base = (Resolve-Path -LiteralPath (Join-Path $repo "dist\native\$Version")).ProviderPath
$manifest = Join-Path $base 'SHA256SUMS.txt'
$listed = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($line in Get-Content -LiteralPath $manifest) {
    if ($line -notmatch '^([a-fA-F0-9]{64})  (.+)$') { throw 'Invalid package checksum manifest line' }
    $expected = $Matches[1]
    $relative = $Matches[2]
    if ([IO.Path]::IsPathRooted($relative) -or ($relative -split '[/\\]') -contains '..') { throw 'Unsafe manifest path' }
    $path = [IO.Path]::GetFullPath((Join-Path $base $relative))
    if (-not $path.StartsWith($base + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Manifest path escaped package' }
    if (-not $listed.Add($relative.Replace('\','/'))) { throw 'Duplicate package manifest entry' }
    $part = $base
    foreach ($segment in ($relative -split '[/\\]')) {
        $part = Join-Path $part $segment
        if ((Get-Item -LiteralPath $part).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Reparse points are not supported in a verified package' }
    }
    $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    if ($actual -ne $expected) { throw "Checksum mismatch: $relative" }
}
foreach ($file in Get-ChildItem -LiteralPath $base -File -Recurse) {
    $relative = $file.FullName.Substring($base.Length + 1).Replace('\','/')
    if ($relative -ne 'SHA256SUMS.txt' -and -not $listed.Contains($relative)) { throw "Unlisted package file: $relative" }
}
Write-Host "Verified $($listed.Count) package files: $base"
if ($Probe) {
    & (Join-Path $base 'clay-registrar.exe') --probe (Join-Path $base 'clay_tip.dll')
    if ($LASTEXITCODE -ne 0) { throw 'Basic COM probe failed' }
}
