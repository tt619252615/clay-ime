param([string]$Version, [switch]$Remove)
# Desktop Taotao (clay-mascot.exe): start her now from package $Version and at
# every sign-in (replacing a running older one), or -Remove: stop her and stop
# starting her at sign-in. Needs no administrator rights.
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$name = 'ClayDesktopMascot'
$root = Join-Path $repo 'dist\native'
if ($Remove) {
    Remove-ItemProperty -LiteralPath $run -Name $name -ErrorAction SilentlyContinue
    Get-Process -Name 'clay-mascot' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase) } |
        Stop-Process
    Write-Host 'Desktop Taotao stopped; she no longer starts at sign-in.'
    return
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Invalid package version' }
$exe = Join-Path $root "$Version\clay-mascot.exe"
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'This package has no clay-mascot.exe; rebuild it with the current scripts\build.ps1.' }
Set-ItemProperty -LiteralPath $run -Name $name -Value ('"' + $exe + '"')
Start-Process -FilePath $exe -ArgumentList '--replace'
Write-Host "Desktop Taotao runs from $Version and starts at every sign-in."
