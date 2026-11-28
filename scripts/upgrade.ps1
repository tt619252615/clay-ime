param([string]$ExpectedOldVersion = '0.2.1', [string]$NewVersion = '0.2.2', [string]$Rollback)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
foreach ($version in @($ExpectedOldVersion,$NewVersion)) {
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
}
$package = Join-Path $repo "dist\native\$NewVersion"
foreach ($version in @($ExpectedOldVersion,$NewVersion)) {
    if (Test-Path -LiteralPath (Join-Path $repo "dist\native\$version\BROKER-VERSION.txt")) {
        throw 'Compatible TIP package: use switch-compatible-tip.ps1 or the registrar rollback snapshot. Do not replace the shared broker with this script.'
    }
}
$registrar = Join-Path $package 'clay-registrar.exe'
if (-not (Test-Path -LiteralPath $registrar)) { throw 'New immutable native package is missing' }
$control = Join-Path $package 'clay-rime-control.exe'
$hostExe = Join-Path $package 'clay-rime-host.exe'
if ($Rollback) {
    if (Test-Path -LiteralPath $control) {
        & $control --shutdown $hostExe
        if ($LASTEXITCODE -ne 0) { throw 'Broker has active sessions or a different installation path; close old input-method apps before rollback.' }
    }
    & $registrar --rollback-dll $Rollback
} else {
    $folder = Join-Path $repo 'outputs\install-backups'
    New-Item -ItemType Directory -Force $folder | Out-Null
    $backup = Join-Path $folder ('dll-upgrade-' + [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss') + '-' + [Guid]::NewGuid().ToString('N') + '.json')
    $oldDll = Join-Path $repo "dist\native\$ExpectedOldVersion\clay_tip.dll"
    $newDll = Join-Path $package 'clay_tip.dll'
    $oldPackage = Join-Path $repo "dist\native\$ExpectedOldVersion"
    $oldControl = Join-Path $oldPackage 'clay-rime-control.exe'
    if (Test-Path -LiteralPath $oldControl) {
        & $oldControl --shutdown (Join-Path $oldPackage 'clay-rime-host.exe')
        if ($LASTEXITCODE -ne 0) { throw 'Old Rime broker still has active sessions; no registration pointer changed.' }
    }
    & $control --check-user-db $hostExe
    if ($LASTEXITCODE -ne 0) { throw 'Old in-process input method still owns the dictionary. Close its apps; existing data and registration remain unchanged.' }
    & (Join-Path $package 'clay-rime-setup.exe') (Join-Path $package 'rime.dll') (Join-Path $package 'data') (Join-Path $env:LOCALAPPDATA 'ClayIME\rime')
    if ($LASTEXITCODE -ne 0) { throw 'Pinyin predeployment failed; old registration unchanged' }
    & $control --ensure-ready $hostExe
    if ($LASTEXITCODE -ne 0) { throw 'New Rime broker did not become ready; old registration unchanged.' }
    & $registrar --upgrade-dll $newDll $oldDll $backup
    if ($LASTEXITCODE -ne 0) {
        & $control --shutdown $hostExe
        throw 'DLL pointer upgrade failed; newly prepared broker shutdown requested. Inspect registrar rollback output.'
    }
    if ($LASTEXITCODE -eq 0) {
        Write-Host "Rollback snapshot: $backup"
        Write-Host 'Only the Clay DLL pointer changed. Existing app processes may keep the old DLL; reopen a test app to use the new version.'
    }
}
if ($LASTEXITCODE -ne 0) { throw 'DLL upgrade/rollback failed; inspect exact stage output' }
