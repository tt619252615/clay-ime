param(
    [Parameter(Mandatory)][string]$ExpectedOldVersion,
    [Parameter(Mandatory)][string]$NewVersion
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
foreach ($v in @($ExpectedOldVersion, $NewVersion)) {
    if ($v -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Invalid package version' }
}
if ($ExpectedOldVersion -eq $NewVersion) { throw 'Choose a different TIP version' }
$root = Join-Path $repo 'dist\native'
$new = Join-Path $root $NewVersion
& "$PSScriptRoot\verify.ps1" -Version $NewVersion -Probe
$brokerVersion = (Get-Content -LiteralPath (Join-Path $new 'BROKER-VERSION.txt') -Raw).Trim()
if ($brokerVersion -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$' -or $brokerVersion -eq $NewVersion) { throw 'Invalid compatible broker version' }
& "$PSScriptRoot\verify.ps1" -Version $brokerVersion
$hostPath = Join-Path $root "$brokerVersion\clay-rime-host.exe"
& (Join-Path $new 'clay-rime-control.exe') --ensure-ready $hostPath
if ($LASTEXITCODE -ne 0) { throw 'Expected broker unavailable; no registration change made.' }
$backupDir = Join-Path $repo 'outputs\install-backups'
New-Item -ItemType Directory -Force $backupDir | Out-Null
$backup = Join-Path $backupDir ('compatible-tip-switch-' + [Guid]::NewGuid().ToString('N') + '.json')
$registrar = Join-Path $new 'clay-registrar.exe'
& $registrar --upgrade-dll (Join-Path $new 'clay_tip.dll') (Join-Path $root "$ExpectedOldVersion\clay_tip.dll") $backup
if ($LASTEXITCODE -ne 0) { throw 'TIP pointer switch failed' }
Write-Host "Compatible broker retained: $hostPath"
Write-Host "Rollback snapshot: $backup (use clay-registrar.exe --rollback-dll; do not stop the shared broker)"
Write-Host 'No application was restarted. Open a new application process to use the new TIP.'
& $registrar --status
if ($LASTEXITCODE -ne 0) { throw 'Unable to read back TIP registration' }
