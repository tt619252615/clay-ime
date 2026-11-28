param([Parameter(Mandatory)][string]$NewVersion)
# Hot update: running apps switch to the input method DLL of $NewVersion within
# about a second, once nothing is being typed there. No app restart, no sign-out.
# The first run switches the registration to clay_tip_loader.dll; apps opened
# before that need one last restart. To roll back, run again with the older version.
# Build TIP-only packages with: .\scripts\build.ps1 -Version <new> -CompatibleBrokerVersion <running broker>
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
if ($NewVersion -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Invalid package version' }
$root = Join-Path $repo 'dist\native'
$new = Join-Path $root $NewVersion
& "$PSScriptRoot\verify.ps1" -Version $NewVersion -Probe
$tip = Join-Path $new 'clay_tip.dll'
$loader = Join-Path $new 'clay_tip_loader.dll'
$registrar = Join-Path $new 'clay-registrar.exe'
if (-not (Test-Path -LiteralPath $loader -PathType Leaf)) { throw 'This package has no clay_tip_loader.dll; rebuild it with the current scripts\build.ps1.' }
# Only the input method DLL is swapped, so it must work with the broker that is
# already running (same rule as switch-compatible-tip.ps1).
$brokerFile = Join-Path $new 'BROKER-VERSION.txt'
if (-not (Test-Path -LiteralPath $brokerFile -PathType Leaf)) { throw 'Hot updates replace only the input method DLL. Build with -CompatibleBrokerVersion <running broker version>.' }
$brokerVersion = (Get-Content -LiteralPath $brokerFile -Raw).Trim()
if ($brokerVersion -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$' -or $brokerVersion -eq $NewVersion) { throw 'Invalid compatible broker version' }
& "$PSScriptRoot\verify.ps1" -Version $brokerVersion
$hostPath = Join-Path $root "$brokerVersion\clay-rime-host.exe"
& (Join-Path $new 'clay-rime-control.exe') --ensure-ready $hostPath
if ($LASTEXITCODE -ne 0) { throw 'Expected broker unavailable; nothing changed.' }
$server = 'HKCU:\Software\Classes\CLSID\{B8D7A560-7E4F-4AA8-9CF4-68A214E1F715}\InprocServer32'
$registered = (Get-ItemProperty -LiteralPath $server).'(default)'
if ([IO.Path]::GetFileName($registered) -ine 'clay_tip_loader.dll') {
    # One-time switch from a plain clay_tip.dll registration to the loader.
    $backupDir = Join-Path $repo 'outputs\install-backups'
    New-Item -ItemType Directory -Force $backupDir | Out-Null
    $backup = Join-Path $backupDir ('hot-loader-switch-' + [Guid]::NewGuid().ToString('N') + '.json')
    & $registrar --upgrade-dll $loader $registered $backup
    if ($LASTEXITCODE -ne 0) { throw 'Switching to the hot-update loader failed; registration unchanged.' }
    Write-Host "Hot updates enabled (rollback snapshot: $backup)."
    Write-Host 'Apps opened before now still run the old DLL until restarted once; later updates need no restart.'
}
& $registrar --hot-switch $tip
if ($LASTEXITCODE -ne 0) { throw 'Hot switch failed; running apps keep their current build.' }
Write-Host "Running apps switch to $NewVersion within about a second once nothing is being typed there."
Write-Host 'Check: %LOCALAPPDATA%\ClayIME\diagnostics.log shows loader_hot_update_applied per app.'
# Desktop Taotao is a separate program: replace the running one with this build.
if (Test-Path -LiteralPath (Join-Path $new 'clay-mascot.exe') -PathType Leaf) {
    & "$PSScriptRoot\mascot.ps1" -Version $NewVersion
}
